use super::{
    layout::{btn, column, row},
    *,
};
use serde_json::Value;
use std::{fmt::Write as _, sync::Arc};

pub(super) const DIFF: usize = 3;
pub(super) const TREE: usize = 4;

#[derive(Clone)]
pub(super) struct Snapshot {
    body: Arc<str>,
    status: u16,
    partial: bool,
    binary: bool,
}

pub(super) struct Preview {
    snapshot: Snapshot,
    json: Option<Value>,
}

pub(super) fn preview(result: &ExecutionResponse) -> Preview {
    let bytes = &result.body;
    let partial = result.full_body.is_some();
    let binary = bytes.contains(&0)
        || std::str::from_utf8(bytes).is_err_and(|e| !partial || e.error_len().is_some());
    let json = if partial || binary {
        None
    } else {
        serde_json::from_slice::<Value>(bytes).ok()
    };
    let body = if binary {
        let mut text = String::from("Binary · first 4 KiB in hex\n");
        for (i, chunk) in bytes[..bytes.len().min(4096)].chunks(16).enumerate() {
            let _ = write!(text, "\n{:06x}   ", i * 16);
            for byte in chunk {
                let _ = write!(text, "{byte:02x} ");
            }
        }
        text
    } else if let Some(value) = &json {
        // A deeply nested document can expand dramatically when indented.
        let mut buffer = vec![0; (bytes.len() * 6 + 4096).min(2 * 1024 * 1024)];
        let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
        if serde_json::to_writer_pretty(&mut cursor, value).is_ok() {
            let len = cursor.position() as usize;
            buffer.truncate(len);
            String::from_utf8(buffer).expect("JSON is UTF-8")
        } else {
            String::from_utf8_lossy(bytes).into_owned()
        }
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    Preview {
        snapshot: Snapshot {
            body: body.into(),
            status: result.status,
            partial,
            binary,
        },
        json,
    }
}

fn diff(old: &Snapshot, new: &Snapshot) -> String {
    let mut out = format!("HTTP {} → HTTP {}\n", old.status, new.status);
    if old.partial || new.partial {
        out.push_str("Partial response · comparing previews only\n");
    }
    if old.binary || new.binary {
        out.push_str("Binary comparison covers only the first 4 KiB\n");
    }
    if old.body == new.body {
        out.push_str("No changes in the displayed body.");
        return out;
    }
    let diff = similar::TextDiff::configure()
        .timeout(Duration::from_millis(150))
        .diff_lines(old.body.as_ref(), new.body.as_ref());
    let mut added = 0;
    let mut removed = 0;
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Insert => added += 1,
            similar::ChangeTag::Delete => removed += 1,
            _ => {}
        }
    }
    let _ = writeln!(out, "+{added} added   −{removed} removed\n");
    let delta = diff
        .unified_diff()
        .context_radius(2)
        .header("Previous", "Current")
        .to_string();
    let mut end = delta.len().min(512 * 1024);
    while !delta.is_char_boundary(end) {
        end -= 1;
    }
    out.push_str(&delta[..end]);
    if end < delta.len() {
        out.push_str("\n… Diff limited to 512 KiB");
    }
    out
}

pub(super) struct Response {
    pub result: ExecutionResponse,
    pub snapshot: Snapshot,
    pub page: usize,
    pub environment: String,
    previous: Option<Snapshot>,
    pages: [Option<Code>; 4],
    generation: Uuid,
    comparing: bool,
    json: Option<Value>,
    tree: Option<Tree>,
}

impl Response {
    pub fn new(
        result: ExecutionResponse,
        display: Preview,
        previous: Option<Snapshot>,
        environment: String,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let highlight = display.json.is_some() && display.snapshot.body.len() <= 256 * 1024;
        let pretty = code(display.snapshot.body.to_string(), highlight, w, cx);
        Self {
            result,
            snapshot: display.snapshot,
            page: 0,
            environment,
            previous,
            pages: [Some(pretty), None, None, None],
            generation: Uuid::new_v4(),
            comparing: false,
            json: display.json,
            tree: None,
        }
    }
    pub fn supports(&self, page: usize) -> bool {
        match page {
            TREE => self
                .json
                .as_ref()
                .is_some_and(|j| j.is_object() || j.is_array()),
            DIFF => self.previous.is_some(),
            1 => !self.snapshot.binary,
            _ => true,
        }
    }
    pub fn copy(&self, cx: &App) -> Option<String> {
        if self.page == TREE {
            return Some(self.snapshot.body.to_string());
        }
        Some(self.pages[self.page].as_ref()?.read(cx).value().to_string())
    }

    pub fn content(&self, id: Uuid, cx: &Cx) -> gpui::Div {
        let box_ = column().flex_1().overflow_hidden();
        if self.page == TREE {
            let Some(tree) = self.tree.as_ref() else {
                return box_;
            };
            let list = gpui::uniform_list(
                ("json-tree", self.generation.as_u128() as usize),
                tree.rows.len(),
                cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                    let Some(response) = v.tab(id).and_then(|t| t.response.as_ref()) else {
                        return vec![];
                    };
                    let Some(tree) = response.tree.as_ref() else {
                        return vec![];
                    };
                    range
                        .filter_map(|index| {
                            tree.rows.get(index).map(|node| node.render(id, index, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full();
            return box_.child(list);
        }
        let Some(editor) = &self.pages[self.page] else {
            return box_.child("Comparing responses…");
        };
        box_.child(
            Editor::new(editor)
                .readonly(true)
                .h(relative(1.))
                .aria_label("Response"),
        )
    }
}

impl InsomniaAppView {
    pub(super) fn response_page(&mut self, id: Uuid, page: usize, w: &mut Window, cx: &mut Cx) {
        let Some(r) = self.tab(id).and_then(|t| t.response.as_mut()) else {
            return;
        };
        if !r.supports(page) {
            return;
        }
        r.page = page;
        cx.notify();
        if page == TREE {
            if r.tree.is_none()
                && let Some(value) = &r.json
            {
                let mut tree = Tree::default();
                tree.open.insert(String::new());
                tree.rebuild(value);
                r.tree = Some(tree);
            }
            return;
        }
        if r.pages[page].is_some() {
            return;
        }
        let text = match page {
            1 => String::from_utf8_lossy(&r.result.body).into_owned(),
            2 => r
                .result
                .headers
                .iter()
                .map(|h| format!("{}: {}", h.name, h.value))
                .collect::<Vec<_>>()
                .join("\n"),
            DIFF if !r.comparing => {
                let Some(old) = r.previous.clone() else {
                    return;
                };
                let new = r.snapshot.clone();
                let generation = r.generation;
                r.comparing = true;
                cx.spawn_in(w, async move |this, cx| {
                    let text = tokio::task::spawn_blocking(move || diff(&old, &new))
                        .await
                        .unwrap_or_else(|_| "Could not compare responses".into());
                    let _ = this.update_in(cx, |v, w, cx| {
                        if let Some(r) = v.tab(id).and_then(|t| t.response.as_mut())
                            && r.generation == generation
                        {
                            r.comparing = false;
                            r.pages[DIFF] = Some(code(text, false, w, cx));
                            cx.notify();
                        }
                    });
                })
                .detach();
                return;
            }
            _ => return,
        };
        r.pages[page] = Some(code(text, false, w, cx));
    }
}

#[derive(Default)]
struct Tree {
    open: HashSet<String>,
    rows: Vec<Node>,
    path_bytes: usize,
}

struct Node {
    path: String,
    depth: usize,
    label: String,
    branch: bool,
}

impl Tree {
    fn rebuild(&mut self, value: &Value) {
        self.rows.clear();
        self.path_bytes = 0;
        if !self.visit(value, "", "$", 0) {
            self.rows.push(Node {
                path: String::new(),
                depth: 0,
                label: "Tree limit reached · use Pretty for the full body".into(),
                branch: false,
            });
        }
    }
    fn visit(&mut self, value: &Value, parent: &str, key: &str, depth: usize) -> bool {
        if self.rows.len() >= 10_000 || self.path_bytes > 2 * 1024 * 1024 {
            return false;
        }
        let path = if depth == 0 {
            String::new()
        } else {
            format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
        };
        self.path_bytes += path.len();
        let (branch, preview) = match value {
            Value::Array(a) => (!a.is_empty(), format!("[{}]", a.len())),
            Value::Object(o) => (!o.is_empty(), format!("{{{}}}", o.len())),
            Value::String(s) => (
                false,
                format!("{:?}", s.chars().take(180).collect::<String>()),
            ),
            _ => (false, value.to_string()),
        };
        let expanded = branch && self.open.contains(&path);
        let arrow = if expanded {
            "▾"
        } else if branch {
            "▸"
        } else {
            "·"
        };
        let name = key
            .chars()
            .take(100)
            .collect::<String>()
            .replace(['\n', '\r'], " ");
        self.rows.push(Node {
            path: path.clone(),
            depth,
            label: format!("{arrow}  {name}   {preview}"),
            branch,
        });
        if !expanded {
            return true;
        }
        match value {
            Value::Array(a) => a
                .iter()
                .enumerate()
                .all(|(i, v)| self.visit(v, &path, &i.to_string(), depth + 1)),
            Value::Object(o) => o.iter().all(|(k, v)| self.visit(v, &path, k, depth + 1)),
            _ => true,
        }
    }
}

impl Node {
    fn render(&self, id: Uuid, index: usize, cx: &Cx) -> gpui::Div {
        let path = self.path.clone();
        let branch = self.branch;
        let theme = Theme::default();
        row()
            .h(px(30.))
            .pl(px(self.depth.min(9) as f32 * 12.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .id(("node", index))
                    .text_color(if branch {
                        theme.accent_hover
                    } else {
                        theme.text_primary
                    })
                    .when(branch, |el| {
                        el.cursor_pointer().hover(move |el| el.bg(theme.bg_hover))
                    })
                    .child(self.label.clone())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if branch
                            && let Some(r) = v.tab(id).and_then(|t| t.response.as_mut())
                            && let (Some(tree), Some(json)) = (&mut r.tree, &r.json)
                        {
                            if !tree.open.remove(&path) {
                                tree.open.insert(path.clone());
                            }
                            tree.rebuild(json);
                            cx.notify();
                        }
                    })),
            )
            .child(
                btn(
                    ("json-copy", index),
                    "Copy",
                    if branch {
                        "Copy JSON subtree"
                    } else {
                        "Copy JSON value"
                    },
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    let Some(r) = v.tab(id).and_then(|t| t.response.as_ref()) else {
                        return;
                    };
                    let Some(node) = r.tree.as_ref().and_then(|t| t.rows.get(index)) else {
                        return;
                    };
                    if let Some(value) = r.json.as_ref().and_then(|j| j.pointer(&node.path)) {
                        let text = value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string());
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        v.note("JSON value copied", false, cx);
                    }
                })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_handles_escaped_keys_and_lists() {
        let json = serde_json::json!({"a/b~": [1,2]});
        let mut tree = Tree::default();
        tree.open.insert(String::new());
        tree.rebuild(&json);
        assert_eq!(tree.rows.len(), 2);
        tree.open.insert("/a~1b~0".into());
        tree.rebuild(&json);
        assert_eq!(
            json.pointer(&tree.rows[3].path),
            Some(&serde_json::json!(2))
        );
    }
    #[test]
    fn diff_includes_status_and_both_sides() {
        let old = Snapshot {
            body: Arc::from("old\n"),
            status: 200,
            partial: false,
            binary: false,
        };
        let new = Snapshot {
            body: Arc::from("new\n"),
            status: 201,
            ..old.clone()
        };
        let output = diff(&old, &new);
        assert!(output.contains("-old") && output.contains("+new") && output.contains("201"));
    }
}
