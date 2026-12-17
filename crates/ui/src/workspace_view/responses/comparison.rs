use super::*;

fn filter(body: &str, keys: &HashSet<&str>) -> Option<String> {
    let mut value = serde_json::from_str::<Value>(body).ok()?;
    fn visit(v: &mut Value, keys: &HashSet<&str>) {
        match v {
            Value::Object(o) => {
                o.retain(|name, _| !keys.contains(name.as_str()));
                for item in o.values_mut() {
                    visit(item, keys);
                }
            }
            Value::Array(a) => {
                for item in a {
                    visit(item, keys);
                }
            }
            _ => {}
        }
    }
    visit(&mut value, keys);
    let mut bytes = vec![0; 2 * 1024 * 1024];
    let mut cursor = std::io::Cursor::new(bytes.as_mut_slice());
    serde_json::to_writer_pretty(&mut cursor, &value).ok()?;
    let len = cursor.position() as usize;
    bytes.truncate(len);
    String::from_utf8(bytes).ok()
}

pub(super) fn compare(old: &Snapshot, new: &Snapshot, ignore: &str) -> String {
    let mut out = String::new();
    for (prefix, item) in [("-", old), ("+", new)] {
        let name = item
            .environment
            .chars()
            .take(100)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>();
        let _ = writeln!(out, "{prefix} {name}  HTTP {}  {} ms", item.status, item.ms);
    }
    if old.partial || new.partial {
        out.push_str("Partial response, comparing previews only\n");
    }
    if old.binary || new.binary {
        out.push_str("Binary comparison covers only the first 4 KiB\n");
    }
    let keys = ignore
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<HashSet<_>>();
    if keys.is_empty() {
        out.push_str(&body_diff(&old.body, &new.body));
    } else if !old.partial
        && !new.partial
        && !old.binary
        && !new.binary
        && let (Some(a), Some(b)) = (filter(&old.body, &keys), filter(&new.body, &keys))
    {
        let _ = writeln!(out, "Ignored JSON fields  {ignore}");
        out.push_str(&body_diff(&a, &b));
    } else {
        out.push_str(
            "Cannot filter these responses. Clear the filter to compare the original previews.",
        );
    }
    out
}

impl InsomniaAppView {
    pub(in crate::workspace_view) fn send_comparison(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        if t.method != SomniaMethod::Get
            || t.running.is_some()
            || !t
                .response
                .as_ref()
                .is_some_and(|r| r.can_compare(t.revision, self.scope().1))
        {
            return;
        }
        let id = t.id;
        self.send(w, cx);
        if let Some(t) = self.tab(id)
            && let Some((token, _)) = &t.running
            && let Some(r) = &mut t.response
        {
            r.compare_request = Some(*token);
        }
    }

    pub(super) fn filter_comparison(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        let Some(r) = self.tab(id).and_then(|t| t.response.as_mut()) else {
            return;
        };
        if r.comparing {
            return;
        }
        if let Some(value) = &r.ignore
            && read(value, cx).len() > 512
        {
            return self.note(tr("Use a shorter list of fields"), true, cx);
        }
        r.pages[DIFF] = None;
        r.lines.clear();
        r.generation = Uuid::new_v4();
        self.response_page(id, DIFF, w, cx)
    }
}
impl Response {
    pub(in crate::workspace_view) fn can_compare(&self, revision: u64, env: Option<Uuid>) -> bool {
        self.get_source
            .is_some_and(|(version, source)| version == revision && source != env)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(body: &str, name: &str, ms: u64) -> Snapshot {
        Snapshot {
            body: body.into(),
            status: 200,
            partial: false,
            binary: false,
            environment: name.into(),
            ms,
        }
    }
    #[test]
    fn ignore_applies_to_both_documents_without_changing_originals() {
        let a = sample(r#"{"id":42,"items":[{"trace":"xx"}],"time":2}"#, "dev", 13);
        let b = sample(
            r#"{"id":42,"items":[{"trace":"yy"}],"time":5}"#,
            "stage",
            33,
        );
        let result = compare(&a, &b, "trace, time");
        assert!(
            result.contains("dev  HTTP 200  13 ms") && result.contains("stage  HTTP 200  33 ms")
        );
        assert!(result.contains("No changes"));
        assert!(!result.contains("xx") && !result.contains("yy"));
        assert!(compare(&a, &b, "").contains("xx"));
    }

    #[test]
    fn partial_responses_never_claim_equal_json() {
        let a = sample("{}", "dev", 1);
        let mut b = a.clone();
        b.partial = true;
        assert!(compare(&a, &b, "trace").contains("Cannot filter"));
        assert!(compare(&a, &b, "").contains("Partial response"));
    }
}
