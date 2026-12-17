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
    pub(super) fn stats(&self) -> String {
        let mut times: Vec<_> = self.rows.iter().map(|o| o.record.elapsed_ms).collect();
        let Some((min, avg, p95, max)) = percentiles(&mut times) else {
            return String::new();
        };
        let rps = times.len() as f64 / self.elapsed.as_secs_f64().max(0.001);
        format!("min {min} · avg {avg} · P95 {p95} · max {max} ms  /  {rps:.1} req/s")
    }
}

// Intentionally omit request names, URLs, credentials, response bodies and raw errors.
fn export(rows: &[Record], json: bool) -> std::io::Result<Vec<u8>> {
    if json {
        return Ok(serde_json::to_vec_pretty(rows)?);
    }
    let mut csv = String::from("number,target,status,elapsed_ms,bytes,success\r\n");
    for r in rows {
        let status = r.status.map_or_else(String::new, |s| s.to_string());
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
        report.detail = Some(code(text, false, w, cx));
        cx.notify();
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
            let result =
                tokio::task::spawn_blocking(move || std::fs::write(path, export(&rows, json)?))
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
    fn missing_status_is_distinct_from_http_failure() {
        let rows = [Record {
            number: 1,
            target: 0,
            status: None,
            elapsed_ms: 50,
            bytes: 0,
            issue: None,
            success: false,
        }];
        assert!(
            export(&rows, false)
                .unwrap()
                .ends_with(b"1,0,,50,0,false\r\n")
        );
        let json: serde_json::Value =
            serde_json::from_slice(&export(&rows, true).unwrap()).unwrap();
        assert!(json[0]["status"].is_null());
    }
}
