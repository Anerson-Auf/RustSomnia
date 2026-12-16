use super::*;

fn preview(result: &ExecutionResponse) -> [String; 3] {
    let headers = result
        .headers
        .iter()
        .map(|h| format!("{}: {}", h.name, h.value))
        .collect::<Vec<_>>()
        .join("\n");
    let raw = if result.body.contains(&0)
        || (result.full_body.is_none() && std::str::from_utf8(&result.body).is_err())
    {
        "Binary response · use Save body to download".to_string()
    } else {
        String::from_utf8_lossy(&result.body).into_owned()
    };
    let pretty = if result.full_body.is_none() {
        serde_json::from_slice::<serde_json::Value>(&result.body)
            .ok()
            .and_then(|v| serde_json::to_string_pretty(&v).ok())
            .filter(|s| s.len() <= 2 * 1024 * 1024)
    } else {
        None
    };
    [pretty.unwrap_or_else(|| raw.clone()), raw, headers]
}
impl InsomniaAppView {
    pub(super) fn send(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        if t.running.is_some() {
            return;
        }
        let request = t.snapshot(cx);
        let id = t.id;
        let token = Uuid::new_v4();
        let env = self.environment().cloned();
        let environment = env
            .as_ref()
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "No environment".into());
        let label = format!(
            "{}  {}  ·  {}",
            method(&request.method),
            request.name,
            environment
        );
        let services = self.services.clone();
        let timeout = Duration::from_secs(self.timeout);
        let job = tokio::spawn(async move {
            let result = tokio::time::timeout(timeout, services.execute_request(request, env))
                .await
                .map_err(|_| format!("Timed out after {} s", timeout.as_secs()))?
                .map_err(|e| e.to_string())?;
            let display = preview(&result);
            Ok::<_, String>((result, display))
        });
        let Some(t) = self.tab(id) else { return };
        t.error = None;
        t.response = None;
        t.running = Some((token, job.abort_handle()));
        self.message = None;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = job
                .await
                .unwrap_or_else(|_| Err("Request interrupted".to_string()));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(t) = v.tab(id) else { return };
                if t.running.as_ref().map(|x| x.0) != Some(token) {
                    return;
                }
                t.running = None;
                match result {
                    Ok((result, [pretty, raw, headers])) => {
                        let status = result.status;
                        let highlight = result.full_body.is_none()
                            && pretty.trim_start().starts_with(['{', '[']);
                        let pages = [
                            code(pretty, highlight, w, cx),
                            code(raw, false, w, cx),
                            code(headers, false, w, cx),
                        ];
                        t.response = Some(Response {
                            result,
                            pages,
                            page: 0,
                            environment,
                        });
                        v.history.insert(0, (id, format!("{status}   {label}")));
                        v.history.truncate(100);
                    }
                    Err(e) => t.error = Some(e),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn download(&mut self, cx: &mut Cx) {
        let Some(resp) = self.current().and_then(|t| t.response.as_ref()) else {
            return;
        };
        let full = resp.result.full_body.clone();
        let bytes = resp.result.body.clone();
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .unwrap_or_else(|| ".".into());
        let path = cx.prompt_for_new_path(std::path::Path::new(&home), Some("response.bin"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let result = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                use std::io::{Seek, Write};
                let mut out = std::fs::File::create(path)?;
                if let Some(full) = full {
                    let mut file = full
                        .lock()
                        .map_err(|_| std::io::Error::other("Response file unavailable"))?;
                    file.rewind()?;
                    std::io::copy(&mut *file, &mut out)?;
                } else {
                    out.write_all(&bytes)?
                }
                out.flush()
            })
            .await;
            let _ = this.update(cx, |v, cx| match result {
                Ok(Ok(())) => v.note("Response saved", false, cx),
                _ => v.note(
                    "Could not save the response. Choose a writable location.",
                    true,
                    cx,
                ),
            });
        })
        .detach()
    }
    pub(super) fn check_update(&mut self, manual: bool, cx: &mut Cx) {
        if self.checking || self.installing {
            return;
        }
        self.checking = true;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let result = tokio::spawn(async move { services.check_updates(manual).await })
                .await
                .unwrap_or_else(|_| Err("Update check failed".into()));
            let _ = this.update(cx, |v, cx| {
                v.checking = false;
                match result {
                    Ok(version) => {
                        v.update = version;
                        if v.update.is_none() && manual {
                            v.note("No newer published release", false, cx)
                        }
                    }
                    Err(e) if manual => v.note(e, true, cx),
                    _ => (),
                }
                cx.notify()
            });
        })
        .detach()
    }
    pub(super) fn update_choice(&mut self, later: bool, cx: &mut Cx) {
        if self.installing {
            return;
        }
        let Some(version) = self.update.clone() else {
            return;
        };
        let services = self.services.clone();
        if later {
            self.update = None;
            cx.notify();
            cx.spawn(async move |this, cx| {
                if let Err(e) = services.postpone_update(version).await {
                    let _ = this.update(cx, |v, cx| v.note(e, true, cx));
                }
            })
            .detach();
            return;
        }
        if self.writing
            || self.editing_panel()
            || self.tabs.iter().any(|t| t.dirty || t.running.is_some())
        {
            return self.note(
                "Finish active requests and save or close drafts before updating",
                true,
                cx,
            );
        }
        self.installing = true;
        self.panel = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::spawn(async move { services.install_update(version).await })
                .await
                .unwrap_or_else(|_| Err("Update failed".into()));
            let _ = this.update(cx, |v, cx| {
                v.installing = false;
                match result {
                    Ok(()) => cx.quit(),
                    Err(e) => v.note(e, true, cx),
                }
            });
        })
        .detach()
    }
}
