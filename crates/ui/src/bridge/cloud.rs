use std::{collections::BTreeMap, path::PathBuf};

pub type Stamp = [u8; 32];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Local,
    Remote,
}

pub type Choices = BTreeMap<String, Side>;

pub enum Action {
    Preview(Choices),
    Apply {
        stamp: Stamp,
        choices: Choices,
        uploads: bool,
        removals: bool,
    },
    Watch {
        uploads: bool,
    },
    Edit,
    Save {
        stamp: Stamp,
        text: String,
    },
}

pub struct Job {
    pub manifest: String,
    pub path: PathBuf,
    pub key: String,
    pub action: Action,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Conflict,
    Download,
    Upload,
    Merge,
    Unchanged,
}

#[derive(Debug)]
pub struct Row {
    pub name: String,
    pub change: Change,
    pub removes: bool,
}

#[derive(Debug, Default)]
pub struct Review {
    pub rows: Vec<Row>,
    pub stamp: Stamp,
}

impl Review {
    pub fn ready(&self, uploads: bool, removals: bool) -> bool {
        !self.rows.is_empty()
            && self.rows.iter().all(|r| {
                r.change != Change::Conflict
                    && (uploads || !matches!(r.change, Change::Upload | Change::Merge))
                    && (removals || !r.removes)
            })
    }
}

pub enum Response {
    Preview(Review),
    Synced(Review),
    Editor { stamp: Stamp, text: String },
    Saved,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_permissions_gate_cloud_deletions_and_conflicts_always_block() {
        let mut plan = Review::default();
        assert!(!plan.ready(true, true));
        plan.rows.push(Row {
            name: "collection".to_owned(),
            change: Change::Merge,
            removes: true,
        });
        assert!(!plan.ready(true, false));
        assert!(!plan.ready(false, true));
        assert!(plan.ready(true, true));
        plan.rows.push(Row {
            name: "environment".to_owned(),
            change: Change::Conflict,
            removes: false,
        });
        assert!(!plan.ready(true, true));
    }
}
