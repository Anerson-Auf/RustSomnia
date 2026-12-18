use super::repo::Repo;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use insomnia_domain::{Body, Collection, MultipartValue};
use ring::{
    aead, digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

pub(super) const MAX: usize = 16 * 1024 * 1024;
const INVALID: &str = "Invalid sync key or snapshot";
const LARGE: &str = "Sync limit is 16 MiB and 10000 items";
const HEADER: &[u8] = b"rustsomnia-git-v1\n";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Config {
    pub(crate) remote: String,
    pub(crate) reference: String,
    key: aead::LessSafeKey,
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Cannot generate random bytes")?;
    Ok(bytes)
}
pub fn generate() -> Result<String> {
    Ok(B64.encode(random::<32>()?))
}

impl Config {
    pub fn new(remote: &str, branch: &str, key: &str) -> Result<Self> {
        let remote = remote.trim();
        if remote.is_empty()
            || remote.len() > 2048
            || remote.chars().any(char::is_control)
            || remote.starts_with(['-', '\\'])
            || remote.starts_with("//")
        {
            return Err("Enter a trusted HTTPS Git URL or absolute local repository path");
        }
        let remote = if remote.starts_with("https://") {
            let u = url::Url::parse(remote).map_err(|_| "Invalid Git URL")?;
            if !u.username().is_empty()
                || u.password().is_some()
                || u.query().is_some()
                || u.fragment().is_some()
                || u.host().is_none()
                || remote.contains('\\')
            {
                return Err("Do not include credentials, query or fragment in Git URL");
            }
            u.to_string()
        } else {
            let path = std::path::Path::new(remote);
            if !path.is_absolute() || !path.is_dir() {
                return Err("Enter a trusted HTTPS Git URL or absolute local repository path");
            }
            remote.to_owned()
        };
        if branch.is_empty()
            || branch.len() > 72
            || !branch
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err("Use letters, digits, underscores or hyphens for the sync name");
        }
        let key = B64.decode(key.trim()).map_err(|_| INVALID)?;
        let key = aead::UnboundKey::new(&aead::AES_256_GCM, &key).map_err(|_| INVALID)?;
        Ok(Self {
            remote,
            reference: format!("refs/heads/rustsomnia/{branch}"),
            key: aead::LessSafeKey::new(key),
        })
    }

    pub fn slot(&self, workspace: Uuid) -> String {
        format!(
            "sync-v1/{workspace}/{}",
            fingerprint(format!("{}\n{}", self.remote, self.reference).as_bytes())
        )
    }

    fn aad(&self, parent: &str) -> aead::Aad<Vec<u8>> {
        aead::Aad::from(format!("rustsomnia-git-v1\n{}\n{parent}", self.reference).into_bytes())
    }

    pub(super) fn seal(&self, parent: &str, mut bytes: Vec<u8>) -> Result<Vec<u8>> {
        let nonce = random::<12>()?;
        self.key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                self.aad(parent),
                &mut bytes,
            )
            .map_err(|_| INVALID)?;
        Ok([HEADER, &nonce, &bytes].concat())
    }
    pub(super) fn open(&self, parent: &str, bytes: &[u8]) -> Result<Vec<Collection>> {
        let raw = bytes.strip_prefix(HEADER).ok_or(INVALID)?;
        if raw.len() < 28 || raw.len() > MAX + 28 {
            return Err(INVALID);
        }
        let nonce = aead::Nonce::try_assume_unique_for_key(&raw[..12]).map_err(|_| INVALID)?;
        let mut data = raw[12..].to_vec();
        let plain = self
            .key
            .open_in_place(nonce, self.aad(parent), &mut data)
            .map_err(|_| INVALID)?;
        let groups: Vec<Collection> = serde_json::from_slice(plain).map_err(|_| INVALID)?;
        validate(&groups)?;
        Ok(groups)
    }
}

fn validate(groups: &[Collection]) -> Result<()> {
    let mut ids = HashSet::new();
    let mut stack = vec![(groups, 1)];
    while let Some((groups, depth)) = stack.pop() {
        for group in groups {
            if depth > 40 || ids.len() + 1 + group.requests.len() > 10000 {
                return Err(LARGE);
            }
            if !ids.insert(group.id) {
                return Err(INVALID);
            }
            for r in &group.requests {
                if !ids.insert(r.id) {
                    return Err(INVALID);
                }
                if matches!(&r.body, Some(Body::Binary(_)))
                    || matches!(&r.body,Some(Body::Multipart(fields)) if fields.iter().any(|f| matches!(f.value,MultipartValue::File(_))))
                {
                    return Err("Remove file attachments before syncing this workspace");
                }
            }
            stack.push((&group.collections, depth + 1));
        }
    }
    Ok(())
}

pub fn fingerprint(data: &[u8]) -> String {
    B64.encode(digest::digest(&digest::SHA256, data))
}
pub fn encode(groups: &[Collection]) -> Result<Vec<u8>> {
    validate(groups)?;
    let data = serde_json::to_vec(groups).map_err(|_| INVALID)?;
    if data.len() > MAX {
        return Err(LARGE);
    }
    Ok(data)
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Mark {
    pub head: String,
    pub digest: String,
}

#[derive(Clone)]
pub struct Conflict {
    pub mark: Mark,
    pub detail: String,
    base: Option<Mark>,
    pending: Option<super::merge::Overlap>,
    decisions: super::merge::Decisions,
}
impl Conflict {
    pub fn field_choice(&self) -> bool {
        self.pending.is_some()
    }
    pub fn deletes_item(&self, remote: bool) -> bool {
        self.pending.as_ref().and_then(|o| o.deleted_on_remote) == Some(remote)
    }
    pub fn structural_choice(&self) -> bool {
        self.pending.as_ref().is_some_and(|o| o.structural())
    }
    pub fn decision_count(&self) -> usize {
        self.decisions.len()
    }
    pub fn destination_choice(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|o| o.field == "destination")
    }
    fn new(mark: Mark, base: Option<Mark>) -> Self {
        Self {
            mark,
            base,
            detail: String::new(),
            pending: None,
            decisions: Default::default(),
        }
    }
}

pub enum Choice {
    Local(Conflict),
    Remote(Conflict),
}
pub enum Outcome {
    Current(Mark),
    Pushed(Mark),
    Incoming {
        mark: Mark,
        groups: Vec<Collection>,
        original: String,
    },
    Conflict(Conflict),
}

pub async fn exchange(
    repo: &Repo,
    c: &Config,
    local: Vec<Collection>,
    previous: Option<Mark>,
    choice: Option<Choice>,
) -> Result<Outcome> {
    let bytes = encode(&local)?;
    let digest = fingerprint(&bytes);
    let head = repo.head(c).await?;
    if head.is_none() && previous.is_some() {
        return Err("Remote branch was removed. Sync paused");
    }
    if let Some(head) = &head {
        let (parent, blob) = repo
            .fetch(c, head, previous.as_ref().map(|m| m.head.as_str()))
            .await?;
        let remote = c.open(&parent, &blob)?;
        let other = fingerprint(&encode(&remote)?);
        if other == digest {
            return Ok(Outcome::Current(Mark {
                head: head.clone(),
                digest,
            }));
        }
        let observed = Mark {
            head: head.clone(),
            digest: digest.clone(),
        };
        let unchanged_local = previous
            .as_ref()
            .map_or(local.is_empty(), |m| m.digest == digest);
        let unchanged_remote = previous.as_ref().is_some_and(|m| m.digest == other);
        let mut conflict = Conflict::new(observed, previous.clone());
        let mut snapshot = None;
        let mut stale = false;
        if let Some(choice) = choice {
            let (expected, remote) = match choice {
                Choice::Local(c) => (c, false),
                Choice::Remote(c) => (c, true),
            };
            if expected.mark != conflict.mark || expected.base != previous {
                stale = true
            } else if let Some(pending) = expected.pending {
                conflict.decisions = expected.decisions;
                conflict.decisions.insert(pending, remote);
            } else {
                snapshot = Some(remote)
            }
        }
        if !unchanged_local
            && !unchanged_remote
            && snapshot.is_none()
            && let Some(base) = previous.as_ref()
        {
            // fetch has already proved that this exact commit is an ancestor.
            let (parent, blob) = repo.snapshot(&base.head).await?;
            let common = c.open(&parent, &blob)?;
            if fingerprint(&encode(&common)?) != base.digest {
                return Err("Saved sync baseline does not match Git history");
            }
            match super::merge::combine(&conflict.decisions, &common, &local, &remote) {
                Ok(_) if stale => return Ok(Outcome::Conflict(conflict)),
                Ok(merged) => {
                    let Ok(data) = encode(&merged) else {
                        conflict.detail = "Incompatible collection structure or size".into();
                        return Ok(Outcome::Conflict(conflict));
                    };
                    let next = fingerprint(&data);
                    if next == other {
                        return Ok(Outcome::Incoming {
                            mark: Mark {
                                head: head.clone(),
                                digest: other,
                            },
                            groups: merged,
                            original: digest,
                        });
                    }
                    let sealed = c.seal(head, data)?;
                    let published = repo.publish(c, Some(head), &sealed).await?;
                    if next == digest {
                        return Ok(Outcome::Pushed(Mark {
                            head: published,
                            digest: next,
                        }));
                    }
                    return Ok(Outcome::Incoming {
                        mark: Mark {
                            head: published,
                            digest: next,
                        },
                        groups: merged,
                        original: digest,
                    });
                }
                Err(overlap) => {
                    conflict.detail = overlap.description();
                    if overlap.can_select() {
                        conflict.pending = Some(overlap)
                    }
                    return Ok(Outcome::Conflict(conflict));
                }
            }
        }
        let use_remote = match snapshot {
            Some(side) => side,
            None if stale => return Ok(Outcome::Conflict(conflict)),
            None if unchanged_local => true,
            None if unchanged_remote => false,
            None => return Ok(Outcome::Conflict(conflict)),
        };
        if use_remote {
            return Ok(Outcome::Incoming {
                mark: Mark {
                    head: head.clone(),
                    digest: other,
                },
                groups: remote,
                original: digest,
            });
        }
    } else if choice.is_some() {
        return Err("Remote branch was removed. Sync paused");
    }
    if local.is_empty() && head.is_none() {
        return Err("Save a collection or connect to a populated branch");
    }
    let sealed = c.seal(head.as_deref().unwrap_or_default(), bytes)?;
    let head = repo.publish(c, head.as_deref(), &sealed).await?;
    Ok(Outcome::Pushed(Mark { head, digest }))
}
