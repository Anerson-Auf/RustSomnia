use super::*;
use engine::Record;
use std::fmt::Write as _;

fn percentiles(times: &mut [u64]) -> Option<(u64, u64, u64, u64)> {
    if times.is_empty() {
        return None;
    }
    let n = times.len();
    let avg = times.iter().sum::<u64>() / n as u64;
    let p95 = *times.select_nth_unstable((n * 95).div_ceil(100) - 1).1;
    Some((*times.iter().min()?, avg, p95, *times.iter().max()?))
}

impl Report {
    pub(super) fn stats(&mut self) -> String {
        let times = &mut self.timings;
        let Some((min, avg, p95, max)) = percentiles(times) else {
            return String::new();
        };
        let rps = times.len() as f64 / self.elapsed.as_secs_f64().max(0.001);
        format!("min {min}, avg {avg}, P95 {p95}, max {max} ms  /  {rps:.1} req/s")
    }
}

// Intentionally omit request names, URLs, credentials, response bodies and raw errors.
#[derive(serde::Serialize)]
struct CheckedRow<'a> {
    #[serde(flatten)]
    record: &'a Record,
    #[serde(skip_serializing_if = "Option::is_none")]
    expected_status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step_failure: Option<&'static str>,
    skipped: bool,
}

fn export(rows: &[Record], json: bool, targets: &[engine::Target]) -> std::io::Result<Vec<u8>> {
    if json {
        let results = rows.iter().map(|record| {
            let step = targets.get(record.target).map(|t| &t.step);
            CheckedRow {
                record,
                expected_status: step.and_then(|s| s.status),
                max_ms: step.and_then(|s| s.max_ms),
                step_failure: record.issue.filter(|_| !record.skipped()),
                skipped: record.skipped(),
            }
        });
        let mut bytes = Vec::new();
        serde::Serializer::collect_seq(&mut serde_json::Serializer::pretty(&mut bytes), results)?;
        return Ok(bytes);
    }
    let mut csv = String::from("number,target,status,elapsed_ms,bytes,success\r\n");
    for r in rows {
        let status = if r.skipped() {
            "skipped".to_owned()
        } else {
            r.status.map_or_else(String::new, |s| s.to_string())
        };
        let _ = write!(
            csv,
            "{},{},{status},{},{},{}\r\n",
            r.number, r.target, r.elapsed_ms, r.bytes, r.success
        );
    }
    Ok(csv.into_bytes())
}

impl InsomniaAppView {
    pub(super) fn inspect_result(&mut self, i: usize, compare: bool, w: &mut Window, cx: &mut Cx) {
        let Some(report) = self.runner.as_mut().and_then(|r| r.report.as_mut()) else {
            return;
        };
        let Some(out) = report.rows.get(i) else {
            return;
        };
        report.live = None;
        if report.selected == Some(i) && !compare {
            report.selected = None;
            report.detail = None;
            w.focus(&self.root, cx);
            return cx.notify();
        }
        let text = if let Some(body) = &out.preview {
            if compare
                && let Some(base) = report.selected.and_then(|n| report.rows.get(n))
                && let Some(previous) = &base.preview
            {
                format!(
                    "#{} → #{}\n{}",
                    base.record.number,
                    out.record.number,
                    responses::body_diff(previous, body)
                )
            } else {
                report.selected = Some(i);
                body.clone()
            }
        } else {
            report.selected = None;
            tr("Preview memory limit reached").to_owned()
        };
        report.show_html = !compare && out.html.is_some();
        if report.show_html
            && let Some(input) = &out.interactive
            && !javascript::visualizer::needs_web(input)
        {
            report.live = Some(interaction::Panel::open(input.clone(), w, cx));
        }
        report.detail = Some(code(text, false, w, cx));
        cx.notify();
    }

    #[cfg(windows)]
    pub(super) fn open_web_preview(&mut self, with_assets: bool, cx: &mut Cx) {
        let Some(report) = self.runner.as_ref().and_then(|r| r.report.as_ref()) else {
            return;
        };
        let Some(input) = report
            .selected
            .and_then(|i| report.rows.get(i))
            .and_then(|out| out.interactive.clone())
        else {
            return;
        };
        let path = with_assets.then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        cx.spawn(async move |this, cx| {
            let assets = if let Some(path) = path {
                let Ok(Ok(Some(mut files))) = path.await else {
                    return;
                };
                let Some(file) = files.pop() else { return };
                Some(file)
            } else {
                None
            };
            if let Err(message) = batch::open_web_preview(&input, assets.as_deref()).await {
                let _ = this.update(cx, |v, cx| v.note(tr(message), true, cx));
            }
        })
        .detach();
    }

    pub(super) fn export_report(&mut self, json: bool, cx: &mut Cx) {
        let Some(report) = self.runner.as_ref().and_then(|r| r.report.as_ref()) else {
            return;
        };
        let rows: Vec<_> = report.rows.iter().map(|o| o.record.clone()).collect();
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .unwrap_or_else(|| ".".into());
        let name = if json { "run.json" } else { "run.csv" };
        let path = cx.prompt_for_new_path(std::path::Path::new(&home), Some(name));
        let identity = report.plan.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let targets = identity.targets.clone();
            let result = tokio::task::spawn_blocking(move || {
                std::fs::write(path, export(&rows, json, &targets)?)
            })
            .await;
            let _ = this.update(cx, |v, cx| {
                let failed = !matches!(result, Ok(Ok(())));
                let msg = tr(if failed {
                    "Could not save report"
                } else {
                    "Report saved"
                });
                if let Some(r) = &mut v.runner
                    && r.report
                        .as_ref()
                        .is_some_and(|report| Arc::ptr_eq(&report.plan, &identity))
                {
                    r.message = Some(msg.into());
                    cx.notify();
                } else {
                    v.note(msg, failed, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nearest_rank_includes_single_result() {
        assert_eq!(percentiles(&mut []), None);
        assert_eq!(percentiles(&mut [3]), Some((3, 3, 3, 3)));
        assert_eq!(
            percentiles(&mut (1..=20).rev().collect::<Vec<_>>()),
            Some((1, 10, 19, 20))
        );
    }
    #[test]
    fn exports_only_numeric_expectations_and_fixed_failure_reasons() {
        let target = engine::Target {
            rpc: None,
            step: scenario::Step {
                status: Some(201),
                max_ms: Some(400),
                header: "private header".into(),
                expected: "private value".into(),
                pointer: "/private".into(),
                ..Default::default()
            },
            request: transfer::blank(),
            options: None,
            delay: Duration::ZERO,
        };
        let record = Record {
            number: 1,
            target: 0,
            status: Some(403),
            elapsed_ms: 47,
            stream: None,
            bytes: 18,
            issue: Some("Step status mismatch"),
            success: false,
        };
        let bytes = export(&[record], true, &[target]).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json[0]["expected_status"], 201);
        assert_eq!(json[0]["status"], 403);
        assert_eq!(json[0]["max_ms"], 400);
        assert_eq!(json[0]["step_failure"], "Step status mismatch");
        assert!(!String::from_utf8(bytes).unwrap().contains("private"));
    }

    #[test]
    fn missing_status_is_distinct_from_http_failure() {
        let rows = [Record {
            number: 1,
            target: 0,
            status: None,
            elapsed_ms: 50,
            stream: None,
            bytes: 0,
            issue: None,
            success: false,
        }];
        assert!(
            export(&rows, false, &[])
                .unwrap()
                .ends_with(b"1,0,,50,0,false\r\n")
        );
        let json: serde_json::Value =
            serde_json::from_slice(&export(&rows, true, &[]).unwrap()).unwrap();
        assert!(json[0]["status"].is_null());
    }
}
