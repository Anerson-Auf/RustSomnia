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
pub(super) struct Hooks<'a> {
    pub plan: &'a Plan,
    pub index: usize,
    pub request: &'a mut Request,
    pub env: &'a mut Option<Environment>,
    pub js: &'a mut javascript::Run,
}

impl Hooks<'_> {
    async fn phase(&mut self, source: &str) -> Result<(), &'static str> {
        self.js
            .phase(source, self.index, self.plan, self.request, self.env, None)
            .await
    }

    async fn after(
        &mut self,
        reply: &rpc::SequenceReply,
        elapsed: u64,
        stream: bool,
    ) -> Result<(), &'static str> {
        let step = &self.plan.targets[self.plan.order[self.index]].step;
        if step.javascript.after.trim().is_empty() {
            return Ok(());
        }
        let meta: serde_json::Value =
            serde_json::from_str(&reply.reply.metadata).map_err(|_| "Invalid response metadata")?;
        let body: serde_json::Value =
            serde_json::from_str(&reply.reply.json).map_err(|_| "Invalid response message")?;
        let context = self.js.grpc.as_mut().ok_or("Missing gRPC script context")?;
        context["sent"] = serde_json::json!(reply.sent_at);
        context["message"] = serde_json::Value::Null;
        context["response"] = serde_json::json!({"metadata":meta["headers"],"trailers":meta["trailers"],
            "messages":if stream{body}else{serde_json::json!([body])},"at":reply.received_at,
            "elapsed":elapsed,"sampled":reply.sampled});
        self.phase(&step.javascript.after)
            .await
            .map_err(|_| "After-response JavaScript failed")
    }
}

impl rpc::Observer for Hooks<'_> {
    fn message<'a>(
        &'a mut self,
        json: &'a [u8],
        timestamp: u64,
        sent: &'a [u64],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            let step = &self.plan.targets[self.plan.order[self.index]].step;
            if step.javascript.message.trim().is_empty() {
                return Ok(());
            }
            let body: serde_json::Value =
                serde_json::from_slice(json).map_err(|_| "Invalid response message")?;
            let context = self.js.grpc.as_mut().ok_or("Missing gRPC script context")?;
            context["sent"] = serde_json::json!(sent);
            context["message"] = serde_json::json!({"data":body,"timestamp":timestamp});
            self.phase(&step.javascript.message)
                .await
                .map_err(|_| "On-message JavaScript failed".into())
        })
    }
}

impl Call {
    pub(super) fn script_context(&self) -> serde_json::Value {
        let body: serde_json::Value = serde_json::from_str(&self.body).unwrap_or_default();
        let metadata: serde_json::Value =
            serde_json::from_str(&self.metadata).unwrap_or_else(|_| serde_json::json!({}));
        let client = self
            .schema
            .streaming(&self.method)
            .is_some_and(|(client, _)| client);
        serde_json::json!({"method":self.method.replace('/',"."),"metadata":metadata,
            "messages":if client{body}else{serde_json::json!([body])}})
    }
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
        mut hooks: Option<Hooks<'_>>,
    ) -> Outcome {
        let target = plan.order[index];
        let step = &plan.targets[target].step;
        let start = std::time::Instant::now();
        let reply = tokio::time::timeout(plan.timeout, async {
            let options = rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
            rpc::invoke_observed(
                &self.schema,
                &self.address,
                &self.method,
                &self.body,
                options,
                self.sequence,
                hooks.as_mut().map(|h| h as &mut dyn rpc::Observer),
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
                let script_error = if let Some(h) = &mut hooks {
                    let stream = self.schema.streaming(&self.method).is_some_and(|(_, s)| s);
                    h.after(&reply, elapsed_ms, stream).await.err()
                } else {
                    None
                };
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
                record.issue =
                    script_error.or_else(|| step.check(&response, elapsed_ms, expected).err());
                record.success = record.issue.is_none();
                (None, Some(engine::preview(&response)))
            }
            Ok(Err(reason)) => (
                Some(match reason.as_str() {
                    "On-message JavaScript failed" => "On-message JavaScript failed",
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
    async fn health() -> (
        Arc<Call>,
        tokio::task::JoinHandle<Result<(), tonic::transport::Error>>,
    ) {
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
        (unary, task)
    }

    #[tokio::test]
    #[ignore = "Needs the installed SDK and RUSTSOMNIA_TEST_RUNNER"]
    async fn runs_postman_scripts_on_each_health_message_and_on_completion() {
        let (unary, server) = health().await;
        for (stream, fail) in [(false, false), (true, false), (true, true)] {
            let mut call = (*unary).clone();
            call.deadline = "12".into();
            if stream {
                call.method = "grpc.health.v1.Health/Watch".into();
                call.sequence.take = Some(1);
            }
            let mut request = Request {
                url: call.address.clone(),
                name: call.method.clone(),
                ..Default::default()
            };
            let mut step = scenario::Step::default();
            let scripts = &mut step.javascript;
            scripts.before = r#"pm.expect(pm.info.eventName).to.equal("beforeInvoke")
                pm.expect(pm.request.methodPath).to.match(/^grpc\.health\.v1\.Health\./)
                pm.expect(pm.request.metadata.get('x-test')).to.equal('private')
                pm.expect(pm.request.messages.idx(0).data).to.eql({})
                pm.environment.set('count','0')"#
                .into();
            scripts.message = if fail {
                "pm.test('bad',()=>pm.expect(pm.message.data.status).to.equal(999))"
            } else {
                r#"pm.expect(pm.info.eventName).to.equal("onIncomingMessage")
                  pm.expect(pm.message.data.status).to.equal(1)
                  pm.expect(pm.message.timestamp).to.be.instanceOf(Date)
                  pm.expect(pm.request.messages.idx(0).timestamp).to.be.instanceOf(Date)
                  pm.environment.set('count',String(+pm.environment.get('count')+1))"#
            }
            .into();
            scripts.after=r#"pm.expect(pm.info.eventName).to.equal("afterResponse")
                pm.expect(pm.response.messages.idx(0).data.status).to.equal(1)
                pm.expect(pm.response.messages.idx(0).timestamp).to.be.instanceOf(Date)
                pm.expect(pm.environment.get('count')).to.equal('1')
                pm.expect(pm.response.statusCode).to.equal(pm.request.methodPath.endsWith('Watch') ? undefined : 0)
                pm.environment.set('finished','ok')"#.into();
            let plan = Plan {
                targets: Arc::new(vec![Target {
                    rpc: Some(Arc::new(call.clone())),
                    request: request.clone(),
                    step,
                    ..Default::default()
                }]),
                order: vec![0].into(),
                timeout: Duration::from_secs(15),
                ..Default::default()
            };
            let mut js = javascript::Run {
                grpc: Some(call.script_context()),
                ..Default::default()
            };
            let mut env = Some(Environment::new("Runner"));
            let mut hooks = Hooks {
                plan: &plan,
                index: 0,
                request: &mut request,
                env: &mut env,
                js: &mut js,
            };
            hooks
                .phase(&plan.targets[0].step.javascript.before)
                .await
                .unwrap();
            let out = call.execute(&plan, 0, None, Some(hooks)).await;
            if fail {
                assert_eq!(out.record.issue, Some("On-message JavaScript failed"));
                assert!(!js.changes.contains_key("finished"));
            } else {
                assert!(out.record.success, "{:?}", out.record.issue);
                assert_eq!(js.changes["finished"].as_deref(), Some("ok"));
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn unary_health_check_and_failed_assertion() {
        let (unary, task) = health().await;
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
            let result = unary.execute(&plan, 0, None, None).await;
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
            let out = watch.execute(&plan, 0, None, None).await;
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
        let out = watch.execute(&plan, 0, None, None).await;
        assert_eq!(out.record.issue, Some("gRPC call timed out"));
        plan.timeout = Duration::from_secs(5);
        let job = tokio::spawn(async move { watch.execute(&plan, 0, None, None).await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        job.abort();
        assert!(job.await.err().unwrap().is_cancelled());
        task.abort()
    }
}
