use super::*;
use std::sync::Weak;

const INVALID: &str = "Incomplete recovery snapshot";
pub(super) const INDEX: &str = "desktop-v2";

#[derive(Serialize, Deserialize)]
struct Index {
    desktop: Desktop,
    drafts: Vec<(Uuid, usize, Uuid)>,
    history: Vec<Uuid>,
}

#[derive(Default)]
pub(in super::super) struct Writer {
    pub(super) seq: u64,
    drafts: HashMap<(Uuid, Uuid), (Weak<Request>, Uuid)>,
    history: HashSet<Uuid>,
}

fn encode<T: Serialize>(v: &T) -> Result<String, String> {
    serde_json::to_string(v).map_err(|e| e.to_string())
}
fn decode<T: serde::de::DeserializeOwned>(v: &str) -> Result<T, String> {
    serde_json::from_str(v).map_err(|_| INVALID.into())
}

pub(super) fn restore(
    index: &str,
    mut read: impl FnMut(&str) -> Result<Option<String>, String>,
) -> Result<Desktop, String> {
    let Index {
        mut desktop,
        drafts,
        history,
    } = decode(index)?;
    for (workspace, position, slot) in drafts {
        let tab = desktop
            .tabs
            .get_mut(&workspace)
            .and_then(|tabs| tabs.open.get_mut(position))
            .ok_or(INVALID)?;
        let request: Request = decode(&read(&format!("{INDEX}/{slot}"))?.ok_or(INVALID)?)?;
        if tab.id != request.id || tab.draft.is_some() {
            return Err(INVALID.into());
        }
        tab.draft = Some(Arc::new(request));
    }
    for id in history {
        let item: Recent = decode(&read(&format!("{INDEX}/{id}"))?.ok_or(INVALID)?)?;
        if item.sequence != id {
            return Err(INVALID.into());
        }
        desktop.history.push(Arc::new(item));
    }
    Ok(desktop)
}

impl Writer {
    pub(super) fn save(
        &mut self,
        seq: u64,
        mut desktop: Desktop,
        write: impl FnOnce(String, Vec<(Uuid, Option<String>)>) -> Result<(), String>,
    ) -> Result<(), String> {
        if seq <= self.seq {
            return Ok(());
        }
        let mut next = Self {
            seq,
            ..Self::default()
        };
        let mut parts = Vec::new();
        let mut drafts = Vec::new();
        for (workspace, tabs) in &mut desktop.tabs {
            for (position, tab) in tabs.open.iter_mut().enumerate() {
                let Some(data) = tab.draft.take() else {
                    continue;
                };
                if desktop.no_drafts || desktop.no_restore {
                    continue;
                }
                let key = (*workspace, tab.id);
                let current = Arc::downgrade(&data);
                let (slot, changed) = if let Some((old, slot)) = self.drafts.get(&key)
                    && old.ptr_eq(&current)
                {
                    (*slot, None)
                } else {
                    (Uuid::new_v4(), Some(encode(&data)?))
                };
                parts.push((slot, changed));
                drafts.push((*workspace, position, slot));
                next.drafts.insert(key, (current, slot));
            }
        }
        let mut history = Vec::new();
        for item in std::mem::take(&mut desktop.history) {
            let id = item.sequence;
            let changed = if self.history.contains(&id) {
                None
            } else {
                Some(encode(&item)?)
            };
            parts.push((id, changed));
            history.push(id);
            next.history.insert(id);
        }
        let json = encode(&Index {
            desktop,
            drafts,
            history,
        })?;
        write(json, parts)?;
        // A failed or superseded write must never make a later save skip a payload.
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> (Desktop, Uuid) {
        let mut d = Desktop::default();
        let ws = Uuid::new_v4();
        let mut tabs = Tabs::default();
        for _ in 0..4 {
            let mut r = transfer::blank();
            r.body = Some(Body::Raw("x".repeat(256 * 1024)));
            tabs.open.push(Opened {
                id: r.id,
                folder: None,
                draft: Some(Arc::new(r)),
            });
        }
        d.tabs.insert(ws, tabs);
        for _ in 0..100 {
            d.history.push(Arc::new(Recent {
                sequence: Uuid::new_v4(),
                workspace: ws,
                request: transfer::blank(),
                label: "fixture".into(),
                status: 200,
                body: "y".repeat(32768),
                partial: false,
                elapsed: 1,
            }));
        }
        (d, ws)
    }

    #[test]
    fn one_edit_keeps_other_drafts_and_history() {
        let (mut d, ws) = example();
        let mut writer = Writer::default();
        let mut stored = HashMap::<String, String>::new();
        let mut index = String::new();
        let mut write = |json: String, parts: Vec<(Uuid, Option<String>)>| {
            index = json;
            for (id, value) in parts {
                if let Some(v) = value {
                    stored.insert(format!("{INDEX}/{id}"), v);
                }
            }
            Ok(())
        };
        writer.save(1, d.clone(), &mut write).unwrap();
        writer
            .save(1, d.clone(), |_, _| panic!("outdated write"))
            .unwrap();
        writer
            .save(2, d.clone(), |json, parts| {
                assert!(json.len() < 8192);
                assert!(parts.iter().all(|(_, data)| data.is_none()));
                write(json, parts)
            })
            .unwrap();
        let tab = &mut d.tabs.get_mut(&ws).unwrap().open[2];
        Arc::make_mut(tab.draft.as_mut().unwrap()).url = "https://example.org/changed".into();
        let before = encode(&d).unwrap();
        assert!(
            writer
                .save(3, d.clone(), |_, _| Err("storage".into()))
                .is_err()
        );
        writer
            .save(4, d, |json, parts| {
                assert_eq!(parts.iter().filter(|(_, part)| part.is_some()).count(), 1);
                let bytes = json.len()
                    + parts
                        .iter()
                        .filter_map(|(_, part)| part.as_ref().map(String::len))
                        .sum::<usize>();
                println!("Full {} bytes, changed {bytes} bytes", before.len());
                assert!(bytes < before.len() / 12);
                write(json, parts)
            })
            .unwrap();
        let restored = restore(&index, |key| Ok(stored.get(key).cloned())).unwrap();
        assert_eq!(encode(&restored).unwrap(), before);
        assert!(restore(&index, |_| Ok(None)).is_err());
    }
    #[test]
    fn recovery_disabled_for_drafts_drops_inactive_payloads_too() {
        let (mut d, _) = example();
        d.no_drafts = true;
        Writer::default()
            .save(1, d, |json, parts| {
                assert!(decode::<Index>(&json).unwrap().drafts.is_empty());
                assert_eq!(parts.len(), 100);
                Ok(())
            })
            .unwrap();
    }
}
