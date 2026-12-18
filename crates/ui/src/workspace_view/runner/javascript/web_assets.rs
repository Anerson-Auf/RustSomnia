//! Resolve exact template URLs against a manifest chosen by the user.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Read, path::Path};

const TOTAL: usize = 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    url: String,
    file: String,
    sha256: String,
}
pub(super) type Bundle = BTreeMap<String, (&'static str, String)>;

fn read(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

pub(super) fn load(manifest: &Path) -> Option<Bundle> {
    let entries: Vec<Entry> = serde_json::from_slice(&read(manifest, 32 * 1024)?).ok()?;
    if !(1..=32).contains(&entries.len()) {
        return None;
    }
    let dir = manifest.parent()?.canonicalize().ok()?;
    let mut budget = TOTAL;
    let mut files = Bundle::new();
    for entry in entries {
        let url = url::Url::parse(&entry.url).ok()?;
        let name = entry.file;
        if url.scheme() != "https"
            || url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || name.starts_with('.')
            || !(name.ends_with(".js") || name.ends_with(".css"))
        {
            return None;
        }
        let kind = if name.ends_with(".css") {
            "style"
        } else {
            "script"
        };
        let path = dir.join(name);
        if path.canonicalize().ok()?.parent() != Some(dir.as_path()) {
            return None;
        }
        let bytes = read(&path, budget)?;
        budget = budget.checked_sub(bytes.len())?;
        if format!("{:x}", Sha256::digest(&bytes)) != entry.sha256.to_ascii_lowercase()
            || files
                .insert(entry.url, (kind, String::from_utf8(bytes).ok()?))
                .is_some()
        {
            return None;
        }
    }
    Some(files)
}

#[test]
fn rejects_changed_files_duplicates_and_paths_outside_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assets.json");
    let file = dir.path().join("lib.js");
    fs::write(&file, b"ok").unwrap();
    let entry = serde_json::json!({"url":"https://example.test/lib","file":"lib.js","sha256":format!("{:x}",Sha256::digest(b"ok"))});
    let check = |value: serde_json::Value| {
        fs::write(&path, value.to_string()).unwrap();
        load(&path).is_some()
    };
    assert!(check(serde_json::json!([entry])));
    assert!(!check(serde_json::json!([entry, entry])));
    for (field, bad) in [
        ("file", "../lib.js"),
        ("file", r"..\lib.js"),
        ("file", "C:lib.js"),
        ("url", "file:///lib.js"),
        ("url", "https://user:pass@example.test/"),
    ] {
        let mut invalid = entry.clone();
        invalid[field] = bad.into();
        assert!(!check(serde_json::json!([invalid])));
    }
    fs::write(&file, b"changed").unwrap();
    assert!(!check(serde_json::json!([entry])));
}
