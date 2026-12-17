use super::*;

pub(super) fn can_poll(method: &SomniaMethod) -> bool {
    matches!(
        method,
        SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
    )
}

impl InsomniaAppView {
    pub(super) fn poll_request(&mut self, interval: Duration, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        if !can_poll(&t.method) {
            return self.note("Polling is available for GET, HEAD and OPTIONS", true, cx);
        }
        let id = t.id;
        let token = Uuid::new_v4();
        let scope = self.scope();
        self.repeat = Some((id, token, interval));
        cx.spawn_in(w, async move |this, cx| {
            loop {
                tokio::time::sleep(interval).await;
                let keep = this
                    .update_in(cx, |v, w, cx| {
                        if !v.repeat.is_some_and(|r| r.1 == token) {
                            return false;
                        }
                        if v.active != Some(id)
                            || v.scope() != scope
                            || v.current()
                                .is_none_or(|t| t.error.is_some() || t.method.is_stream())
                        {
                            v.repeat = None;
                            cx.notify();
                            return false;
                        }
                        if v.panel.is_none()
                            && v.browser.is_none()
                            && !v.runner_visible()
                            && !v.writing
                            && v.current().is_some_and(|t| t.running.is_none())
                        {
                            v.send(w, cx)
                        }
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
        self.send(w, cx);
    }
    pub(super) fn send(&mut self, w: &mut Window, cx: &mut Cx) {
        self.send_kind(false, w, cx)
    }
    pub(super) fn send_kind(&mut self, schema: bool, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        if let Some(g) = &t.graphql {
            if t.method != SomniaMethod::Post {
                return self.note(tr("Choose POST for GraphQL"), true, cx);
            }
            if !schema && let Err(e) = g.validate(self.graph_scope(t, cx), cx) {
                return self.note(tr(&e).to_owned(), true, cx);
            }
        } else if schema {
            return;
        }
        if t.method.is_stream() {
            return self.connect_stream(w, cx);
        }
        if t.running.is_some() {
            return;
        }
        if self.desktop.confirm_prod
            && self.is_production()
            && !matches!(
                t.method,
                SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
            )
        {
            let id = t.id;
            let revision = t.revision;
            let scope = self.scope();
            let prompt = w.prompt(
                PromptLevel::Warning,
                "Send a write to production?",
                Some(&format!("{} {}", method(&t.method), read(&t.url, cx))),
                &["Cancel", "Send"],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if matches!(prompt.await, Ok(1)) {
                    let _ = this.update_in(cx, |v, w, cx| {
                        if v.scope() == scope
                            && v.current().is_some_and(|t| {
                                t.id == id && t.revision == revision && t.running.is_none()
                            })
                        {
                            v.send_http(schema, w, cx)
                        }
                    });
                }
            })
            .detach();
            return;
        }
        self.send_http(schema, w, cx)
    }
    pub(super) fn is_production(&self) -> bool {
        self.environment().is_some_and(|e| {
            e.name
                .split(|c: char| !c.is_alphanumeric())
                .any(|s| matches!(s.to_lowercase().as_str(), "prod" | "production" | "прод"))
        })
    }
    fn send_http(&mut self, schema: bool, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        let get_source = (t.method == SomniaMethod::Get).then(|| (t.revision, self.scope().1));
        let previous = t.response.as_ref().map(|r| r.snapshot.clone());
        let mut request = self.effective(t, cx);
        let context = schema.then(|| self.graph_scope(t, cx));
        if schema {
            request.body = Some(graphql::schema_body());
        }
        let id = t.id;
        let token = Uuid::new_v4();
        let rule = self.environment().filter(|_| !schema).and_then(|env| {
            self.desktop
                .captures
                .get(&id)
                .cloned()
                .map(|(name, path)| (env.id, name, path))
        });
        let env = self.environment().cloned();
        let environment = env
            .as_ref()
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "No environment".into());
        let keep_history = !self.desktop.no_history && !schema;
        let sent = keep_history.then(|| request.clone());
        let options = match self.request_profile(&request, t.folder) {
            Ok(p) => p,
            Err(e) => return self.note(tr(e), true, cx),
        };

        let services = self.services.clone();
        let workspace = self.ws().id;
        let timeout = Duration::from_secs(self.timeout);
        self.defer_restart();
        let job = tokio::spawn(async move {
            let result = tokio::time::timeout(
                timeout,
                services.execute_request(
                    workspace,
                    request,
                    env,
                    options,
                    crate::bridge::ResponseCapture::Full,
                ),
            )
            .await
            .map_err(|_| format!("Timed out after {} s", timeout.as_secs()))?
            .map_err(|e| e.to_string())?;

            tokio::task::spawn_blocking(move || {
                let display = super::responses::preview(&result);
                let extracted =
                    rule.filter(|_| (200..300).contains(&result.status))
                        .map(|(env, key, path)| {
                            let value = if result.full_body.is_some() {
                                Err("Response exceeds preview size".to_owned())
                            } else {
                                automation::extract(&result.body, &path)
                            };
                            (env, key, value)
                        });
                let sent = sent.filter(|req| {
                    serde_json::to_vec(req).is_ok_and(|bytes| bytes.len() <= 128 * 1024)
                });
                (result, display, extracted, sent)
            })
            .await
            .map_err(|_| "Could not prepare response preview".to_owned())
        });
        let Some(t) = self.tab(id) else { return };
        t.error = None;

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
                let success = result.is_ok();
                let compare = t.response.as_ref().and_then(|r| r.compare_request) == Some(token);
                match result {
                    Ok((result, display, extracted, sent)) => {
                        if let Some((env, key, value)) = extracted {
                            v.capture(env, key, value, w, cx)
                        }
                        if let Some(sent) = sent {
                            v.recent(sent, &result)
                        } else if keep_history {
                            v.note("Request over 128 KiB · skipped history", false, cx)
                        }
                        if let Some(t) = v.tab(id) {
                            let response =
                                Response::new(result, display, previous, environment, w, cx);
                            if let Some(context) = context
                                && let Some(g) = &mut t.graphql
                            {
                                g.load(context, response.document());
                            }
                            t.response = Some(response);
                        }
                    }
                    Err(e) => t.error = Some(e),
                }
                if success && let Some(r) = v.tab(id).and_then(|t| t.response.as_mut()) {
                    r.get_source = get_source;
                    if compare {
                        v.response_page(id, responses::DIFF, w, cx);
                    }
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
        let bytes = if full.is_none() {
            resp.result.body.clone()
        } else {
            Vec::new()
        };
        self.defer_restart();
        cx.notify();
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
}
