//! Atomic encrypted recovery. The index and its referenced payloads change together.
use super::*;

impl SqliteWorkspaceRepository {
    #[cfg(windows)]
    pub fn write_recovery(
        &self,
        index: String,
        parts: Vec<(Uuid, Option<String>)>,
    ) -> Result<(), String> {
        use std::collections::HashSet;
        const ERROR: &str = "Could not commit local recovery";
        let index = secrets::crypt(index.into_bytes(), true).map_err(|_| ERROR)?;
        let mut live = HashSet::with_capacity(parts.len());
        let mut changes = Vec::new();
        for (id, part) in parts {
            let key = format!("desktop-v2/{id}");
            if !live.insert(key.clone()) {
                return Err("Duplicate recovery entry".into());
            }
            if let Some(value) = part {
                let bytes = secrets::crypt(value.into_bytes(), true).map_err(|_| ERROR)?;
                changes.push((key, bytes));
            }
        }
        let mut conn = self.conn.lock().map_err(|_| ERROR)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| ERROR)?;
        let save = || -> rusqlite::Result<()> {
            let mut upsert = tx.prepare_cached(
                "INSERT INTO local_state(key,payload) VALUES (?1,?2)
              ON CONFLICT(key) DO UPDATE SET payload=excluded.payload",
            )?;
            for (key, bytes) in changes {
                upsert.execute(params![key, bytes])?;
            }
            let stored = tx
                .prepare_cached("SELECT key FROM local_state WHERE key GLOB 'desktop-v2/*'")?
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let mut purge = tx.prepare_cached("DELETE FROM local_state WHERE key=?1")?;
            for key in stored {
                if !live.remove(&key) {
                    purge.execute([key])?;
                }
            }
            if !live.is_empty() {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            upsert.execute(params!["desktop-v2", index])?;
            purge.execute(["desktop-v1"])?;
            Ok(())
        };
        save().map_err(|_| ERROR)?;
        tx.commit().map_err(|_| ERROR.into())
    }

    #[cfg(not(windows))]
    pub fn write_recovery(&self, _: String, _: Vec<(Uuid, Option<String>)>) -> Result<(), String> {
        Err("Encrypted local storage requires Windows".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn delta_is_atomic_and_only_rewrites_changed_rows() {
        let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let first = format!("desktop-v2/{a}");
        let other = format!("desktop-v2/{b}");
        db.write_local("desktop-v1", "legacy".into()).unwrap();
        db.write_local("unrelated", "keep".into()).unwrap();
        db.write_recovery(
            "start".into(),
            vec![(a, Some("body-one".into())), (b, Some("body-two".into()))],
        )
        .unwrap();
        assert_eq!(db.read_local("desktop-v1").unwrap(), None);
        let raw = || {
            db.conn
                .lock()
                .unwrap()
                .query_row(
                    "SELECT payload FROM local_state WHERE key=?1",
                    [&first],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .unwrap()
        };
        let original = raw();
        assert!(!original.windows(8).any(|s| s == b"body-one"));
        db.write_recovery("next".into(), vec![(a, None), (b, Some("updated".into()))])
            .unwrap();
        assert_eq!(raw(), original);
        assert!(
            db.write_recovery(
                "broken".into(),
                vec![(a, Some("discarded".into())), (Uuid::new_v4(), None)]
            )
            .is_err()
        );
        assert_eq!(
            db.read_local("desktop-v2").unwrap().as_deref(),
            Some("next")
        );
        assert_eq!(raw(), original);
        assert_eq!(db.read_local(&other).unwrap().as_deref(), Some("updated"));
        db.write_recovery("closed".into(), vec![(a, None)]).unwrap();
        assert_eq!(db.read_local(&other).unwrap(), None);
        assert_eq!(db.read_local("unrelated").unwrap().as_deref(), Some("keep"));
    }
}
