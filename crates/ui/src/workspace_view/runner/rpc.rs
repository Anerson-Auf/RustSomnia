use super::*;
use insomnia_protocol_grpc as rpc;

#[derive(Clone, serde::Serialize)]
pub(super) struct StreamStats {
    pub sent: usize,
    pub received: usize,
    pub first_reply_ms: Option<u64>,
    pub sampled: bool,
}

pub(super) struct Controls {
    direction: (bool, bool),
    count: Field,
    interval: Field,
    wait: bool,
}
impl Controls {
    pub(super) fn new(rpc: &Call, w: &mut Window, cx: &mut Cx) -> Option<Self> {
        let direction = rpc.schema.streaming(&rpc.method)?;
        if direction == (false, false) {
            return None;
        }
        Some(Self {
            direction,
            count: field("", tr("All"), false, w, cx),
            interval: field("0", "0", false, w, cx),
            wait: false,
        })
    }

    pub(super) fn sequence(&self, cx: &App) -> Result<rpc::Sequence, &'static str> {
        let take = if self.direction == (false, true) && !read(&self.count, cx).trim().is_empty() {
            Some(number(
                &self.count,
                1,
                128,
                "Sample 1 to 128 replies from a server stream",
                cx,
            )? as usize)
        } else {
            None
        };
        let gap = Duration::from_millis(number(
            &self.interval,
            0,
            60000,
            "Use a message interval from 0 to 60000 ms",
            cx,
        )?);
        Ok(rpc::Sequence {
            take,
            gap,
            wait_for_reply: self.wait,
        })
    }

    pub(super) fn view(&self, cx: &Cx) -> gpui::Div {
        use layout::{btn, row};
        let (client, server) = self.direction;
        let name = if client {
            "Message interval, ms"
        } else {
            "First replies (blank for all)"
        };
        let mode = match self.direction {
            (true, true) => "Bidirectional stream",
            (true, false) => "Client stream",
            _ => "Server stream",
        };
        let f = if client { &self.interval } else { &self.count };
        row()
            .gap_2()
            .flex_wrap()
            .text_xs()
            .child(tr(mode))
            .child(tr(name))
            .child(
                div()
                    .w(px(90.))
                    .child(Input::new(f).small().aria_label(tr(name))),
            )
            .when(client && server, |r| {
                r.child(
                    btn(
                        "grpc-pace",
                        tr("Wait for each reply"),
                        "Wait for each reply",
                    )
                    .selected(self.wait)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(ctrl) = v.runner.as_mut().and_then(|r| r.stream.as_mut()) {
                            ctrl.wait = !ctrl.wait;
                            cx.notify()
                        }
                    })),
                )
            })
    }
}

#[derive(Clone)]
pub(in crate::workspace_view) struct Call {
    pub sequence: rpc::Sequence,
    pub schema: Arc<rpc::Schema>,
    pub address: String,
    pub method: String,
    pub body: String,
    pub metadata: String,
    pub deadline: String,
}
impl Call {
    pub(in crate::workspace_view) fn validate(&self) -> Result<(), String> {
        rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
        self.schema
            .validate_batch(&self.address, &self.method, &self.body)
    }

    pub(super) async fn execute(
        &self,
        plan: &Plan,
        index: usize,
        expected: Option<&str>,
    ) -> Outcome {
        let target = plan.order[index];
        let step = &plan.targets[target].step;
        let start = std::time::Instant::now();
        let reply = tokio::time::timeout(plan.timeout, async {
            let options = rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
            rpc::invoke_sequence(
                &self.schema,
                &self.address,
                &self.method,
                &self.body,
                options,
                self.sequence,
            )
            .await
        })
        .await;
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let mut record = engine::Record {
            stream: None,
            number: index + 1,
            target,
            status: None,
            elapsed_ms,
            bytes: 0,
            issue: None,
            success: false,
        };
        let (failure, preview) = match reply {
            Ok(Ok(reply)) => {
                if self.schema.streaming(&self.method) != Some((false, false)) {
                    record.stream = Some(StreamStats {
                        sent: reply.sent,
                        received: reply.received,
                        first_reply_ms: reply.first_ms,
                        sampled: reply.sampled,
                    });
                }
                let body = reply.reply.json.into_bytes();
                let body_size = body.len() as u64;
                let response = ExecutionResponse {
                    status: 0,
                    headers: vec![],
                    body,
                    body_size,
                    headers_elapsed: Duration::ZERO,
                    dns: Duration::ZERO,
                    connect: Duration::ZERO,
                    details: String::new(),
                    full_body: None,
                    elapsed: start.elapsed(),
                };
                record.status = (!reply.sampled).then_some(0);
                record.bytes = body_size;
                record.issue = step.check(&response, elapsed_ms, expected).err();
                record.success = record.issue.is_none();
                (None, Some(engine::preview(&response)))
            }
            Ok(Err(reason)) => (
                Some(match reason.as_str() {
                    "gRPC deadline exceeded" | "gRPC DeadlineExceeded" => "gRPC call timed out",
                    "Stream ended before the requested sample" => {
                        "Stream ended before the requested sample"
                    }
                    "Unexpected bidirectional reply count"
                    | "Stream ended before all messages were exchanged" => {
                        "Incomplete gRPC message exchange"
                    }
                    "Unexpected response count or stream exceeds 128 messages"
                    | "Response exceeds 4 MiB" => "gRPC response limit exceeded",
                    _ => "gRPC call failed",
                }),
                None,
            ),
            Err(_) => (Some("gRPC call timed out"), None),
        };
        if let Some(message) = failure {
            record.issue = Some(message);
        }
        Outcome {
            record,
            preview,
            ..Default::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio_stream::wrappers::TcpListenerStream;
    #[tokio::test]
    async fn unary_health_check_and_failed_assertion() {
        let (_reporter, service) = tonic_health::server::health_reporter();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(
            tonic::transport::Server::builder()
                .add_service(service)
                .serve_with_incoming(TcpListenerStream::new(listener)),
        );
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("health.proto");
        std::fs::write(&file,r#"syntax = "proto3";
            package grpc.health.v1;
            message Input {string service=1;}
            message Output {int32 status=1;}
            service Health {rpc Check(Input) returns (Output);rpc Watch(Input) returns (stream Output);}"#).unwrap();
        let schema = Arc::new(rpc::local(vec![file]).unwrap());
        assert!(
            schema
                .validate_batch(&address, "grpc.health.v1.Health/Watch", "{}")
                .is_ok()
        );
        let unary = Arc::new(Call {
            sequence: Default::default(),
            schema,
            address,
            method: "grpc.health.v1.Health/Check".into(),
            body: "{}".into(),
            metadata: r#"{"x-test":"private"}"#.into(),
            deadline: "3".into(),
        });
        unary.validate().unwrap();
        for (value, ok) in [("1", true), ("2", false)] {
            let step = scenario::Step {
                pointer: "/status".into(),
                expected: value.into(),
                ..Default::default()
            };
            let plan = Plan {
                targets: Arc::new(vec![Target {
                    rpc: Some(unary.clone()),
                    step,
                    ..Default::default()
                }]),
                order: vec![0].into(),
                timeout: Duration::from_secs(4),
                ..Default::default()
            };
            let result = unary.execute(&plan, 0, None).await;
            assert_eq!(result.record.status, Some(0));
            assert_eq!(result.record.success, ok);
            assert!(!result.preview.unwrap().contains("private"));
        }
        let mut watch = (*unary).clone();
        watch.method = "grpc.health.v1.Health/Watch".into();
        watch.sequence.take = Some(1);
        watch.validate().unwrap();
        for (want, pass) in [("1", true), ("7", false)] {
            let plan = Plan {
                targets: Arc::new(vec![Target {
                    rpc: Some(Arc::new(watch.clone())),
                    step: scenario::Step {
                        pointer: "/0/status".into(),
                        expected: want.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }]),
                order: vec![0].into(),
                timeout: Duration::from_secs(2),
                ..Default::default()
            };
            let out = watch.execute(&plan, 0, None).await;
            let stats = out.record.stream.as_ref().unwrap();
            assert_eq!((stats.sent, stats.received, stats.sampled), (1, 1, true));
            assert!(stats.first_reply_ms.is_some());
            assert_eq!(out.record.status, None);
            assert_eq!(out.record.success, pass);
            assert!(
                !serde_json::to_string(&out.record)
                    .unwrap()
                    .contains("private")
            );
        }
        let mut plan = Plan {
            targets: Arc::new(vec![Target::default()]),
            order: vec![0].into(),
            timeout: Duration::from_millis(100),
            ..Default::default()
        };
        watch.sequence.take = None;
        let out = watch.execute(&plan, 0, None).await;
        assert_eq!(out.record.issue, Some("gRPC call timed out"));
        plan.timeout = Duration::from_secs(5);
        let job = tokio::spawn(async move { watch.execute(&plan, 0, None).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        job.abort();
        assert!(job.await.err().unwrap().is_cancelled());
        task.abort()
    }
}
