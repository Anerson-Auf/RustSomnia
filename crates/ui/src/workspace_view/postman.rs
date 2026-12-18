use super::*;
use crate::bridge::cloud::{
    Action as Operation, Change, Choices, Job, Response as Reply, Review, Side, Stamp,
};
use gpui_component::Disableable;
use layout::{btn, column, row};
use std::path::PathBuf;

mod view;

const TEMPLATE: &str = r#"{
  "region": "us",
  "collection": "",
  "environment": null,
  "globals": null,
  "packages": {}
}"#;

pub(super) struct Panel {
    pub visible: bool,
    manifest: Code,
    mirror: Field,
    key: Field,
    editor: Option<(Stamp, Code)>,
    review: Option<Review>,
    choices: Choices,
    uploads: bool,
    removals: bool,
    synced: bool,
    pending: Option<Uuid>,
    timer: Option<Uuid>,
    message: &'static str,
    failed: bool,
}

impl Panel {
    pub fn label(&self) -> &'static str {
        if self.pending.is_some() {
            "Syncing…"
        } else if self.failed {
            "Postman paused"
        } else if self.timer.is_some() {
            "Postman Auto"
        } else {
            "Postman Cloud"
        }
    }

    pub(super) fn blocks_switch(&self) -> bool {
        self.pending.is_some() || self.editor.is_some()
    }

    fn reset(&mut self) {
        self.choices.clear();
        self.review = None;
        self.synced = false;
        self.uploads = false;
        self.removals = false;
        self.message = "";
        self.failed = false;
    }

    fn complete(&mut self, result: Result<Reply, &'static str>, w: &mut Window, cx: &mut Cx) {
        self.pending = None;
        self.review = None;
        self.synced = false;
        self.removals = false;
        self.failed = result.is_err();
        self.message = match result {
            Ok(Reply::Preview(plan)) => {
                let conflicts = plan.rows.iter().any(|r| r.change == Change::Conflict);
                self.review = Some(plan);
                if conflicts {
                    "Resolve conflicts before syncing"
                } else {
                    "Review the changes before applying"
                }
            }
            Ok(Reply::Synced(plan)) => {
                self.synced = true;
                self.review = Some(plan);
                self.choices.clear();
                "Mirror synced"
            }
            Ok(Reply::Editor { stamp, text }) => {
                self.reset();
                self.editor = Some((stamp, code(text, true, w, cx)));
                "Edit resources only. Keep the binding and original IDs."
            }
            Ok(Reply::Saved) => {
                self.editor = None;
                "Saved locally. Preview to upload edits."
            }
            Err(error) => {
                self.timer = None;
                self.choices.clear();
                self.uploads = false;
                error
            }
        };
        cx.notify();
    }
}

impl InsomniaAppView {
    pub(super) fn open_cloud(&mut self, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        let s = self.postman.get_or_insert_with(|| Panel {
            visible: true,
            manifest: code(TEMPLATE.into(), true, w, cx),
            mirror: field("", tr("Private mirror path"), false, w, cx),
            key: field(
                "",
                tr("API key or leave blank for POSTMAN_API_KEY"),
                true,
                w,
                cx,
            ),
            editor: None,
            review: None,
            choices: Choices::new(),
            uploads: false,
            removals: false,
            synced: false,
            pending: None,
            timer: None,
            message: "",
            failed: false,
        });
        s.visible = true;
        cx.notify();
    }

    pub(super) fn hide_cloud(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(s) = &mut self.postman {
            if s.pending.is_some() {
                return;
            }
            if s.editor.is_some() {
                s.message = "Save or discard your local edits first";
                return cx.notify();
            }
            if s.timer.is_none() {
                self.postman = None;
            } else {
                s.visible = false;
            }
        }
        w.focus(&self.root, cx);
        cx.notify();
    }

    fn cloud_file(&mut self, kind: FileKind, w: &mut Window, cx: &mut Cx) {
        let Some(s) = self
            .postman
            .as_mut()
            .filter(|s| s.pending.is_none() && s.review.is_none())
        else {
            return;
        };
        let id = Uuid::new_v4();
        s.pending = Some(id);
        cx.notify();
        let result = if matches!(kind, FileKind::New) {
            let home = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .unwrap_or_else(|| ".".into());
            let dialog =
                cx.prompt_for_new_path(std::path::Path::new(&home), Some("postman-mirror.json"));
            cx.background_executor()
                .spawn(async move { dialog.await.ok()?.ok()? })
        } else {
            let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            cx.background_executor()
                .spawn(async move { dialog.await.ok()?.ok()??.pop() })
        };
        cx.spawn_in(w, async move |this, cx| {
            let file = match result.await {
                Some(path) if matches!(kind, FileKind::Manifest) => Some(
                    tokio::task::spawn_blocking(move || manifest_text(path))
                        .await
                        .unwrap_or(None),
                ),
                Some(path) => Some(path.to_str().map(String::from)),
                None => None,
            };
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(s) = v.postman.as_mut().filter(|s| s.pending == Some(id)) else {
                    return;
                };
                s.pending = None;
                match file {
                    Some(Some(text)) => {
                        s.reset();
                        if matches!(kind, FileKind::Manifest) {
                            s.manifest = code(text, true, w, cx);
                        } else {
                            s.mirror = field(&text, tr("Private mirror path"), false, w, cx);
                        }
                    }
                    Some(None) => s.message = "Cannot open the selected file",
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cloud_run(&mut self, action: Operation, w: &mut Window, cx: &mut Cx) {
        let Some(s) = self.postman.as_mut().filter(|s| s.pending.is_none()) else {
            return;
        };
        let id = Uuid::new_v4();
        let offline = matches!(action, Operation::Edit | Operation::Save { .. });
        let job = Job {
            path: read(&s.mirror, cx).into(),
            manifest: s.manifest.read(cx).value().to_string(),
            key: if offline {
                String::new()
            } else {
                read(&s.key, cx)
            },
            action,
        };
        s.pending = Some(id);
        s.message = "Working…";
        s.failed = false;
        let services = self.services.clone();
        let task = tokio::spawn(async move { services.postman_cloud(job).await });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await.unwrap_or(Err("Sync interrupted"));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(s) = v.postman.as_mut().filter(|s| s.pending == Some(id)) else {
                    return;
                };
                s.complete(result, w, cx);
                if let Some(token) = s.timer {
                    v.schedule_cloud(token, w, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn schedule_cloud(&mut self, token: Uuid, w: &mut Window, cx: &mut Cx) {
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(300))
                .await;
            let _ = this.update_in(cx, |v, w, cx| {
                if let Some(s) = v.postman.as_ref().filter(|s| s.timer == Some(token)) {
                    v.cloud_run(Operation::Watch { uploads: s.uploads }, w, cx);
                }
            });
        })
        .detach();
    }
}

#[derive(Clone, Copy)]
enum FileKind {
    New,
    Existing,
    Manifest,
}

fn manifest_text(path: PathBuf) -> Option<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(65537)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() <= 65536).then_some(text)
}
