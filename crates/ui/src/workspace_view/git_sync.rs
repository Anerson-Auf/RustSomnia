use super::*;
use gpui_component::Disableable;
use layout::{btn, column, row};
use rustsomnia_sync as sync;
use std::sync::Arc;
use sync::{Choice, Config, Mark, Outcome, encode, exchange, fingerprint};

struct Work(tokio::task::AbortHandle);
impl Drop for Work {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Active {
    token: Uuid,
    config: Arc<Config>,
    last: Option<Mark>,
    verified_revision: Option<u64>,
    conflict: Option<sync::Conflict>,
    task: Option<Work>,
    failed: bool,
}

pub(super) struct Client {
    pub visible: bool,
    remote: Field,
    branch: Field,
    key: Field,
    active: Option<Active>,
    message: String,
}

fn needs_snapshot(verified: Option<u64>, current: u64, last: Option<&Mark>, choice: bool) -> bool {
    choice || last.is_none() || verified != Some(current)
}

impl Client {
    pub fn label(&self) -> Option<&'static str> {
        let active = self.active.as_ref()?;
        Some(if active.conflict.is_some() {
            "Git conflict"
        } else if active.failed {
            "Git paused"
        } else if active.task.is_some() {
            "Syncing…"
        } else {
            "Git sync"
        })
    }

    pub fn view(&self, name: &str, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let size = w.viewport_size();
        let enabled = self.active.is_some();
        let busy = self.active.as_ref().is_some_and(|s| s.task.is_some());
        let conflict = self.active.as_ref().and_then(|s| s.conflict.as_ref());
        let can_copy = !read(&self.key, cx).is_empty();
        let destination = column()
            .gap_2()
            .child(
                row()
                    .child(div().flex_1().truncate().child(format!(
                        "{}   {}",
                        tr("Git sync"),
                        name
                    )))
                    .child(
                        btn("sync-hide", "×", "Close  Esc")
                            .on_click(cx.listener(|v, _, w, cx| v.hide_sync(w, cx))),
                    ),
            )
            .child(div().text_xs().text_color(t.text_secondary).child(tr(
                "Use a trusted HTTPS remote or an absolute local bare repository path.",
            )))
            .child(
                Input::new(&self.remote)
                    .disabled(enabled)
                    .aria_label(tr("Git repository")),
            )
            .child(
                row().gap_2().child("rustsomnia/").child(
                    div().flex_1().child(
                        Input::new(&self.branch)
                            .disabled(enabled)
                            .aria_label(tr("Sync name")),
                    ),
                ),
            );
        let key_row = row()
            .gap_2()
            .child(
                div().flex_1().child(
                    Input::new(&self.key)
                        .disabled(enabled)
                        .aria_label(tr("Shared encryption key")),
                ),
            )
            .child(
                btn("sync-generate", tr("New key"), "New key")
                    .disabled(enabled || can_copy)
                    .on_click(cx.listener(|v, _, w, cx| {
                        if let Some(client) = &mut v.git_sync {
                            match sync::generate() {
                                Ok(key) => {
                                    client.key = field(&key, "", true, w, cx);
                                    client.message =
                                        tr("Save a copy of the key before leaving this workspace")
                                            .into();
                                }
                                Err(e) => client.message = tr(e).into(),
                            }
                            cx.notify();
                        }
                    })),
            )
            .child(
                btn("sync-copy", tr("Copy key"), "Copy key")
                    .disabled(!can_copy)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(client) = &mut v.git_sync {
                            cx.write_to_clipboard(ClipboardItem::new_string(read(&client.key, cx)));
                            client.message =
                                tr("Key copied. Save it privately and clear your clipboard").into();
                            cx.notify();
                        }
                    })),
            );
        let schedule = tr(
            "Every 20 seconds, publish saved collections and apply incoming changes. Anyone with the key can read and change requests, including inline credentials. Environments and history stay local.",
        );
        let lifetime = tr(
            "Closing this dialog keeps sync active. Switching workspaces stops sync and forgets the key.",
        );
        let notice = column()
            .gap_2()
            .child(div().text_xs().text_color(t.text_secondary).child(schedule))
            .child(div().text_xs().text_color(t.text_secondary).child(lifetime))
            .child(
                div()
                    .text_sm()
                    .text_color(t.accent_hover)
                    .child(self.message.clone()),
            )
            .when_some(conflict, |card, mark| {
                card.child(div().text_xs().child(format!(
                    "{} {}  {}",
                    tr("Both copies changed. Choose which to keep. Remote commit"),
                    &mark.mark.head[..8],
                    mark.detail
                )))
                .when(mark.structural_choice(), |card| {
                    card.child(div().text_xs().text_color(t.text_secondary).child(tr(
                        "Review the item and parent IDs. A folder deletion includes its contents.",
                    )))
                })
                .when(mark.decision_count() > 0, |card| {
                    card.child(div().text_xs().child(format!(
                        "{} {}",
                        tr("Unpublished choices"),
                        mark.decision_count()
                    )))
                })
            });
        let actions = row()
            .flex_wrap()
            .gap_2()
            .child(div().flex_1())
            .when(!enabled, |el| {
                el.child(
                    btn(
                        "sync-enable",
                        tr("Enable encrypted sync"),
                        "Enable encrypted sync",
                    )
                    .primary()
                    .on_click(cx.listener(|v, _, w, cx| v.enable_sync(w, cx))),
                )
            })
            .when(enabled, |el| {
                el.child(
                    btn("sync-stop", tr("Stop sync"), "Stop sync")
                        .on_click(cx.listener(|v, _, w, cx| v.stop_sync(w, cx))),
                )
                .when(conflict.is_none(), |el| {
                    el.child(
                        btn("sync-now", tr("Sync now"), "Sync now")
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|v, _, w, cx| v.sync_now(None, w, cx))),
                    )
                })
                .when(conflict.is_some(), |el| {
                    el.child(
                        btn(
                            "sync-local",
                            tr(if conflict.is_some_and(|c| c.deletes_item(false)) {
                                "Apply local deletion"
                            } else {
                                "Keep local"
                            }),
                            "Keep local",
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.resolve_sync(false, w, cx))),
                    )
                    .child(
                        btn(
                            "sync-remote",
                            tr(if conflict.is_some_and(|c| c.deletes_item(true)) {
                                "Apply remote deletion"
                            } else {
                                "Use remote"
                            }),
                            "Use remote",
                        )
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.resolve_sync(true, w, cx))),
                    )
                })
            });
        let card = column()
            .w((size.width - px(32.)).min(px(660.)))
            .max_h(size.height - px(32.))
            .p_4()
            .gap_3()
            .rounded_lg()
            .shadow_lg()
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .border_1()
            .border_color(t.border)
            .child(destination)
            .child(key_row)
            .child(notice)
            .child(actions);
        column()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x07070D99))
            .child(card)
    }
}

impl InsomniaAppView {
    pub(super) fn open_sync(&mut self, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        let s = self.git_sync.get_or_insert_with(|| Client {
            visible: true,
            remote: field("", tr("Git repository"), false, w, cx),
            branch: field("collection", tr("Sync name"), false, w, cx),
            key: field("", tr("Shared encryption key"), true, w, cx),
            message: String::new(),
            active: None,
        });
        s.visible = true;
        if s.active.is_none() {
            focus(&s.remote, w, cx);
        }
        cx.notify();
    }
    pub(super) fn hide_sync(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(s) = &mut self.git_sync {
            s.visible = false;
        }
        w.focus(&self.root, cx);
        cx.notify();
    }
    fn stop_sync(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(s) = &mut self.git_sync {
            s.active = None;
            s.key = field("", tr("Shared encryption key"), true, w, cx);
            s.message = tr("Sync stopped").into();
        }
        cx.notify();
    }

    fn enable_sync(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(s) = &mut self.git_sync else { return };
        if s.active.is_some() {
            return;
        }
        let config = match Config::new(
            &read(&s.remote, cx),
            &read(&s.branch, cx),
            &read(&s.key, cx),
        ) {
            Ok(c) => Arc::new(c),
            Err(e) => {
                s.message = tr(e).into();
                return cx.notify();
            }
        };
        let token = Uuid::new_v4();
        s.active = Some(Active {
            token,
            config,
            last: None,
            verified_revision: None,
            task: None,
            conflict: None,
            failed: false,
        });
        self.sync_now(None, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(20))
                    .await;
                let active = this.update_in(cx, |v, w, cx| {
                    let Some(a) = v
                        .git_sync
                        .as_ref()
                        .and_then(|s| s.active.as_ref())
                        .filter(|a| a.token == token)
                    else {
                        return false;
                    };
                    if !a.failed && a.conflict.is_none() {
                        v.sync_now(None, w, cx);
                    }
                    true
                });
                if !matches!(active, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    fn resolve_sync(&mut self, remote: bool, w: &mut Window, cx: &mut Cx) {
        let Some(a) = self.git_sync.as_ref().and_then(|s| s.active.as_ref()) else {
            return;
        };
        let Some(mark) = a.conflict.clone() else {
            return;
        };
        let token = a.token;
        let msg = if mark.deletes_item(remote) {
            "Delete this item and its contents despite changes on the other side?"
        } else if mark.deletes_item(!remote) {
            "Keep this item and its contents despite deletion on the other side?"
        } else if mark.structural_choice() {
            if remote {
                "Apply the remote structure for this conflict?"
            } else {
                "Apply the local structure for this conflict?"
            }
        } else if mark.destination_choice() {
            if remote {
                "Use the remote destination and request data together?"
            } else {
                "Use the local destination and request data together?"
            }
        } else if mark.field_choice() {
            if remote {
                "Use the remote value for this field?"
            } else {
                "Use the local value for this field?"
            }
        } else if remote {
            "Replace saved collections with the remote copy? Local changes will be lost."
        } else {
            "Publish local collections as the next revision of this branch?"
        };
        let response = w.prompt(
            PromptLevel::Warning,
            tr(msg),
            mark.field_choice().then_some(mark.detail.as_str()),
            &[tr("Cancel"), tr("Continue")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(1) = response.await {
                let _ = this.update_in(cx, |v, w, cx| {
                    if v.git_sync
                        .as_ref()
                        .and_then(|s| s.active.as_ref())
                        .is_some_and(|a| a.token == token)
                    {
                        v.sync_now(
                            Some(if remote {
                                Choice::Remote(mark)
                            } else {
                                Choice::Local(mark)
                            }),
                            w,
                            cx,
                        );
                    }
                });
            }
        })
        .detach();
    }

    fn sync_now(&mut self, choice: Option<Choice>, w: &mut Window, cx: &mut Cx) {
        let Some(active) = self.git_sync.as_ref().and_then(|s| s.active.as_ref()) else {
            return;
        };
        if self.writing || active.task.is_some() {
            return;
        }
        let token = active.token;
        if !self.ws().unloaded.is_empty() {
            return self.fetch_collection(
                move |v, w, cx| {
                    if v.git_sync
                        .as_ref()
                        .and_then(|s| s.active.as_ref())
                        .is_some_and(|a| a.token == token)
                    {
                        v.sync_now(choice, w, cx);
                    }
                },
                w,
                cx,
            );
        }
        let config = active.config.clone();
        let last = active.last.clone();
        let services = self.services.clone();
        let ws = self.ws();
        let id = ws.id;
        let revision = self.saved_revision;
        let groups = needs_snapshot(
            active.verified_revision,
            revision,
            last.as_ref(),
            choice.is_some(),
        )
        .then(|| ws.collections.clone());
        let slot = config.slot(id);
        let job = tokio::spawn(async move {
            let repo = sync::Repo::new(&config).await?;
            if groups.is_none() {
                let mark = last.ok_or("Cannot read sync state")?;
                let unchanged = repo.head(&config).await?.as_ref() == Some(&mark.head);
                return Ok(unchanged.then_some(Outcome::Current(mark)));
            }
            let last = if last.is_some() {
                last
            } else {
                services
                    .read_local(&slot)
                    .map_err(|_| "Cannot read sync state")?
                    .map(|s| serde_json::from_str(&s).map_err(|_| "Cannot read sync state"))
                    .transpose()?
            };
            exchange(&repo, &config, groups.unwrap(), last, choice)
                .await
                .map(Some)
        });
        let s = self.git_sync.as_mut().unwrap();
        s.active.as_mut().unwrap().task = Some(Work(job.abort_handle()));
        s.message = tr("Syncing…").into();
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let outcome = job.await.unwrap_or(Err("Git task stopped"));
            let _ = this.update_in(cx, |v, w, cx| {
                if v.ws().id != id {
                    return;
                }
                let Some(s) = v.git_sync.as_mut() else { return };
                let Some(a) = s.active.as_mut().filter(|a| a.token == token) else {
                    return;
                };
                a.task = None;
                a.failed = false;
                let outcome = match outcome {
                    Ok(Some(value)) => Ok(value),
                    Ok(None) => {
                        a.verified_revision = None;
                        v.sync_now(None, w, cx);
                        return;
                    }
                    Err(e) => Err(e),
                };
                match outcome {
                    Ok(Outcome::Pushed(mark)) => v.synced(token, mark, revision, "Published", cx),
                    Ok(Outcome::Current(mark)) => v.synced(token, mark, revision, "Up to date", cx),
                    Ok(Outcome::Conflict(mark)) => {
                        a.conflict = Some(mark);
                        s.message = tr("Git conflict").into();
                    }
                    Ok(Outcome::Incoming {
                        mark,
                        groups,
                        original,
                    }) => v.pull_sync(token, mark, groups, &original, w, cx),
                    Err(msg) => {
                        s.message = tr(msg).into();
                        a.failed = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn synced(&mut self, token: Uuid, mark: Mark, revision: u64, status: &str, cx: &mut Cx) {
        let id = self.ws().id;
        let Some(s) = &mut self.git_sync else { return };
        let Some(a) = s.active.as_mut().filter(|a| a.token == token) else {
            return;
        };
        a.conflict = None;
        a.failed = false;
        if a.last.as_ref() != Some(&mark) {
            let slot = a.config.slot(id);
            if self
                .services
                .write_local(&slot, serde_json::to_string(&mark).unwrap())
                .is_err()
            {
                a.failed = true;
                s.message = tr("Cannot save sync state").into();
                return cx.notify();
            }
        }
        s.message = format!("{}  {}", tr(status), &mark.head[..8]);
        a.last = Some(mark);
        a.verified_revision = Some(revision);
        cx.notify();
    }

    fn pull_sync(
        &mut self,
        token: Uuid,
        mark: Mark,
        groups: Vec<Collection>,
        original: &str,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if !self.can_switch()
            || self.runner.is_some()
            || self.browser.is_some()
            || self.panel.is_some()
            || self.repeat.is_some()
            || self.tabs.iter().any(|t| t.live.is_some())
            || !encode(&self.ws().collections).is_ok_and(|b| fingerprint(&b) == original)
        {
            self.git_sync.as_mut().unwrap().message =
                tr("Waiting for saved tabs and an idle workspace").into();
            return;
        }
        let mut ws = self.ws().clone();
        ws.collections = groups;
        let s = self.git_sync.as_mut().unwrap();
        s.message = tr("Applying remote revision").into();
        // A failed SQLite write never advances the common revision.
        if let Some(a) = &mut s.active {
            a.failed = true;
        }
        self.persist(
            ws,
            move |v, w, cx| {
                for i in (0..v.tabs.len()).rev() {
                    let t = &v.tabs[i];
                    if !t.saved || t.dirty || t.running.is_some() || t.live.is_some() {
                        continue;
                    }
                    let id = t.id;
                    if let Some((folder, r)) = locate(&v.ws().collections, id) {
                        v.tabs[i] = Tab::new(r.clone(), Some(folder), true, w, cx);
                    } else {
                        v.remove_tab(id, w, cx);
                    }
                }
                v.expanded = v.ws().collections.iter().map(|g| g.id).collect();
                v.revision += 1;
                v.synced(token, mark, v.saved_revision, "Received", cx);
            },
            w,
            cx,
        );
    }
}

#[test]
fn idle_polls_require_a_verified_key_and_the_exact_saved_revision() {
    let mark = Mark {
        head: "head".into(),
        digest: "digest".into(),
    };
    assert!(needs_snapshot(None, 4, Some(&mark), false));
    assert!(needs_snapshot(Some(4), 4, None, false));
    assert!(!needs_snapshot(Some(4), 4, Some(&mark), false));
    assert!(needs_snapshot(Some(4), 5, Some(&mark), false));
    assert!(needs_snapshot(Some(4), 4, Some(&mark), true));
}
