use super::{
    layout::{btn, column, row},
    *,
};
use crate::bridge::{ApplyUpdate, UpdateProgress};
use tokio::{sync::watch, task::AbortHandle};

pub(super) enum UpdatePhase {
    Idle,
    Downloading {
        job: AbortHandle,
        progress: UpdateProgress,
        restart: bool,
    },
    Ready(ApplyUpdate),
    Restarting,
}

fn progress_label(progress: UpdateProgress) -> (String, Option<f32>) {
    let mb = |bytes: u64| bytes as f64 / 1_000_000.;
    match progress {
        UpdateProgress::Connecting => ("Connecting to GitHub…".into(), None),
        UpdateProgress::Verifying => ("Verifying signature and preparing update…".into(), Some(1.)),
        UpdateProgress::Downloading {
            bytes,
            total,
            bytes_per_second,
        } => {
            let speed = mb(bytes_per_second);
            let done = mb(bytes);
            if let Some(size) = total.filter(|&n| n > 0) {
                let fraction = (bytes as f32 / size as f32).min(1.);
                let percent = (fraction * 100.) as u32;
                (
                    format!(
                        "{percent}%   ·   {done:.1} / {:.1} MB   ·   {speed:.1} MB/s",
                        mb(size)
                    ),
                    Some(fraction),
                )
            } else {
                (format!("{done:.1} MB   ·   {speed:.1} MB/s"), None)
            }
        }
    }
}

impl InsomniaAppView {
    pub(super) fn check_update(&mut self, manual: bool, cx: &mut Cx) {
        if self.checking || !matches!(self.update_phase, UpdatePhase::Idle) {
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

    fn postpone(&mut self, cx: &mut Cx) {
        if self.checking {
            return;
        }
        let Some(version) = self.update.take() else {
            return;
        };
        self.update_phase = UpdatePhase::Idle;
        cx.notify();
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if let Err(e) = services.postpone_update(version).await {
                let _ = this.update(cx, |v, cx| v.note(e, true, cx));
            }
        })
        .detach();
    }

    fn ready_to_restart(&self) -> bool {
        self.can_restart()
            && self.postman.is_none()
            && !self
                .git_sync
                .as_ref()
                .is_some_and(|s| s.visible || s.label().is_some())
    }

    pub(super) fn defer_restart(&mut self) {
        if let UpdatePhase::Downloading { restart, .. } = &mut self.update_phase {
            *restart = false;
        }
    }

    pub(super) fn can_switch(&self) -> bool {
        !self.writing
            && self.login_pending.is_none()
            && !self.postman.as_ref().is_some_and(|s| s.blocks_switch())
            && !self.runner_busy()
            && self.single.is_none()
            && self.grpc.is_none()
            && self.mcp.is_none()
            && !self.tabs.iter().any(|t| t.dirty || t.running.is_some())
    }

    fn can_restart(&self) -> bool {
        self.can_switch()
            && !self.runner_visible()
            && self.repeat.is_none()
            && self.panel.is_none()
            && !self.contract.as_ref().is_some_and(|s| s.dirty || s.visible)
            && self.local_mock.is_none()
            && self.browser.is_none()
    }

    fn restart(&mut self, w: &Window, cx: &mut Cx) {
        if !self.ready_to_restart() {
            return self.note(
                "Finish requests and save or close drafts before restarting",
                true,
                cx,
            );
        }
        if !matches!(self.update_phase, UpdatePhase::Ready(_)) {
            return;
        }
        if !self.flush_session(w, cx, false) {
            return;
        }
        if let UpdatePhase::Ready(apply) =
            std::mem::replace(&mut self.update_phase, UpdatePhase::Restarting)
        {
            match apply() {
                Ok(()) => cx.quit(),
                Err(e) => {
                    self.update_phase = UpdatePhase::Idle;
                    self.note(e, true, cx);
                }
            }
        }
    }

    fn start_update(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.checking || !matches!(self.update_phase, UpdatePhase::Idle) {
            return;
        }
        let Some(version) = self.update.clone() else {
            return;
        };
        let services = self.services.clone();
        let (tx, mut rx) = watch::channel(UpdateProgress::Connecting);
        let task = tokio::spawn(async move { services.prepare_update(version, tx).await });
        let id = task.id();
        self.update_phase = UpdatePhase::Downloading {
            job: task.abort_handle(),
            progress: UpdateProgress::Connecting,
            restart: self.ready_to_restart(),
        };
        self.message = None;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            while rx.changed().await.is_ok() {
                let latest = *rx.borrow_and_update();
                let _ = this.update_in(cx, |v, _, cx| {
                    if let UpdatePhase::Downloading { job, progress, .. } = &mut v.update_phase
                        && job.id() == id
                    {
                        *progress = latest;
                        cx.notify();
                    }
                });
            }
            let result = task
                .await
                .unwrap_or_else(|_| Err("Update interrupted".to_string()));
            let _ = this.update_in(cx, |v, w, cx| {
                let UpdatePhase::Downloading { job, restart, .. } = &v.update_phase else {
                    return;
                };
                if job.id() != id {
                    return;
                }
                let restart = *restart && w.is_window_active() && v.ready_to_restart();
                match result {
                    Ok(apply) => {
                        v.update_phase = UpdatePhase::Ready(apply);
                        if restart {
                            v.restart(w, cx);
                        }
                    }
                    Err(e) => {
                        v.update_phase = UpdatePhase::Idle;
                        v.note(e, true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn update_banner(&self, version: &str, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let line = row().bg(t.bg_selected).px_3().h(px(38.)).flex_shrink_0();
        let label = |text: String| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(t.text_primary)
                .child(text)
        };
        let later = btn("later", "Later", "Remind me tomorrow")
            .on_click(cx.listener(|v, _, _, cx| v.postpone(cx)));
        match &self.update_phase {
            UpdatePhase::Idle => {
                let url =
                    format!("https://github.com/Anerson-Auf/Rustsomnia/releases/tag/v{version}");
                let action = if self.ready_to_restart() {
                    "Update & restart"
                } else {
                    "Download"
                };
                line.child(label(format!("Rustsomnia {version} is available")))
                    .child(
                        btn("notes", "What's new", "Open release notes on GitHub")
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .child(later)
                    .child(
                        btn("install", action, "Download and verify the signed update")
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.start_update(w, cx))),
                    )
            }
            UpdatePhase::Downloading {
                progress, restart, ..
            } => {
                let (text, fraction) = progress_label(*progress);
                let mut status = column().flex_1().gap_1().child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(t.text_primary)
                        .child(format!("v{version}   ·   {text}")),
                );
                if let Some(fraction) = fraction {
                    status = status.child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded_full()
                            .bg(t.bg_panel)
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(t.accent)
                                    .w(relative(fraction)),
                            ),
                    );
                }
                line.child(status)
                    .when(*restart, |el| {
                        el.child(
                            btn("defer", "Restart later", "Keep working after download").on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.defer_restart();
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .child(
                        btn("cancel-update", "Cancel", "Cancel download").on_click(cx.listener(
                            |v, _, _, cx| {
                                if let UpdatePhase::Downloading { job, .. } = &v.update_phase {
                                    job.abort();
                                    v.update_phase = UpdatePhase::Idle;
                                    v.note("Update cancelled", false, cx);
                                }
                            },
                        )),
                    )
            }
            UpdatePhase::Ready(_) => line
                .child(label(format!("Rustsomnia {version} is ready to install")))
                .child(later)
                .child(
                    btn(
                        "restart",
                        "Restart now",
                        "Restart to apply the verified update",
                    )
                    .primary()
                    .on_click(cx.listener(|v, _, w, cx| v.restart(w, cx))),
                ),
            UpdatePhase::Restarting => line.child(label("Restarting Rustsomnia…".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_uses_received_bytes_and_handles_unknown_size() {
        let report = |total| {
            progress_label(UpdateProgress::Downloading {
                bytes: 640_000,
                total,
                bytes_per_second: 2_500_000,
            })
        };
        let (text, fraction) = report(Some(1_000_000));
        assert!(text.contains("64%") && text.contains("2.5 MB/s"));
        assert_eq!(fraction, Some(0.64));
        assert_eq!(report(None).1, None);
        assert_eq!(report(Some(0)).1, None);
    }
}
