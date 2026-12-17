use super::sync::{Config, MAX};
use std::process::Stdio;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
};

type Result<T> = std::result::Result<T, &'static str>;
const FAILED: &str = "Git operation failed. Check access and connectivity";
const FOREIGN: &str = "Use a dedicated RustSomnia branch";
const IDENTITY: &str = "Set your global Git name and email before publishing";

/// Never check out remote files, evaluate attributes or stage unrelated files.
pub struct Repo {
    dir: tempfile::TempDir,
    network: bool,
    #[cfg(test)]
    pub identity: Option<(String, String)>,
}

fn command() -> Command {
    let mut cmd = Command::new("git");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.env_clear();
    for var in [
        "PATH",
        "SystemRoot",
        "WINDIR",
        "PATHEXT",
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "LANG",
        "XDG_CONFIG_HOME",
    ] {
        if let Some(value) = std::env::var_os(var) {
            cmd.env(var, value);
        }
    }
    cmd.kill_on_drop(true)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GCM_INTERACTIVE", "Never");
    cmd
}

fn oid(bytes: &[u8]) -> Result<String> {
    let s = std::str::from_utf8(bytes).map_err(|_| FAILED)?.trim();
    if s.len() != 40 || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(FAILED);
    }
    Ok(s.into())
}

impl Repo {
    pub async fn new(config: &Config) -> Result<Self> {
        let repo = Self {
            dir: tempfile::tempdir().map_err(|_| "Cannot create temporary Git directory")?,
            network: config.remote.starts_with("https://"),
            #[cfg(test)]
            identity: None,
        };
        repo.run(&["init", "--bare", "--template="], &[]).await?;
        Ok(repo)
    }

    async fn run(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
        let mut cmd = command();
        let hooks = self.dir.path().join("disabled-hooks");
        cmd.current_dir(self.dir.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                self.dir.path().join("no-global-config"),
            )
            .env(
                "GIT_ALLOW_PROTOCOL",
                if self.network { "https" } else { "file" },
            )
            .args([
                "-c",
                "http.followRedirects=false",
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "-c",
                "fetch.fsckObjects=true",
                "-c",
                "protocol.allow=never",
                "-c",
            ])
            .arg(format!("core.hooksPath={}", hooks.display()));
        #[cfg(windows)]
        if self.network {
            cmd.args([
                "-c",
                "credential.helper=manager",
                "-c",
                "http.sslBackend=schannel",
            ]);
        }
        let mut child = cmd
            .args(args)
            .spawn()
            .map_err(|_| "Install Git and add it to PATH")?;
        let mut stdin = child.stdin.take().ok_or(FAILED)?;
        let stdout = child.stdout.take().ok_or(FAILED)?;
        let write = async move {
            let result = stdin.write_all(input).await;
            drop(stdin);
            result
        };
        let read = async move {
            let mut reader = stdout.take((MAX + 1025) as u64);
            let mut output = Vec::new();
            reader.read_to_end(&mut output).await?;
            Ok::<_, std::io::Error>(output)
        };
        let run = async {
            let ((), output, exit) =
                tokio::try_join!(write, read, child.wait()).map_err(|_| FAILED)?;
            if !exit.success() || output.len() > MAX + 1024 {
                return Err(FAILED);
            }
            Ok(output)
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), run)
            .await
            .map_err(|_| "Git timed out")?
    }

    pub async fn head(&self, c: &Config) -> Result<Option<String>> {
        let bytes = self
            .run(&["ls-remote", "--refs", &c.remote, &c.reference], &[])
            .await?;
        if bytes.is_empty() {
            return Ok(None);
        }
        let (id, reference) = std::str::from_utf8(&bytes)
            .map_err(|_| FAILED)?
            .trim()
            .split_once('\t')
            .ok_or(FAILED)?;
        if reference != c.reference {
            return Err(FAILED);
        }
        Ok(Some(oid(id.as_bytes())?))
    }

    pub(crate) async fn fetch(
        &self,
        c: &Config,
        head: &str,
        previous: Option<&str>,
    ) -> Result<(String, Vec<u8>)> {
        self.run(
            &[
                "fetch",
                "--no-tags",
                "--no-recurse-submodules",
                if previous.is_some_and(|old| old != head) {
                    "--depth=256"
                } else {
                    "--depth=1"
                },
                &c.remote,
                &c.reference,
            ],
            &[],
        )
        .await?;
        if oid(&self.run(&["rev-parse", "FETCH_HEAD"], &[]).await?)? != head {
            return Err("Branch changed during sync. Retry");
        }
        if let Some(previous) = previous
            && previous != head
        {
            let old = oid(previous.as_bytes())?;
            self.run(&["merge-base", "--is-ancestor", &old, head], &[])
                .await
                .map_err(|_| "Remote history changed. Sync paused")?;
        }
        self.snapshot(head).await
    }

    pub(crate) async fn snapshot(&self, revision: &str) -> Result<(String, Vec<u8>)> {
        let hash = oid(revision.as_bytes())?;
        let head = hash.as_str();
        let tree = self.run(&["ls-tree", "-z", head], &[]).await?;
        let row = std::str::from_utf8(&tree).map_err(|_| FOREIGN)?;
        let blob = row
            .strip_prefix("100644 blob ")
            .and_then(|s| s.strip_suffix("\tcollection.enc\0"))
            .ok_or(FOREIGN)?;
        let blob = oid(blob.as_bytes()).map_err(|_| FOREIGN)?;
        let meta = self.run(&["cat-file", "commit", head], &[]).await?;
        let header = std::str::from_utf8(&meta)
            .map_err(|_| FOREIGN)?
            .split("\n\n")
            .next()
            .unwrap_or_default();
        let mut parents = header.lines().filter_map(|s| s.strip_prefix("parent "));
        let parent = parents
            .next()
            .map(|s| oid(s.as_bytes()))
            .transpose()?
            .unwrap_or_default();
        if parents.next().is_some() {
            return Err(FOREIGN);
        }
        Ok((parent, self.run(&["cat-file", "blob", &blob], &[]).await?))
    }

    async fn identity(&self) -> Result<(String, String)> {
        #[cfg(test)]
        if let Some(identity) = &self.identity {
            return Ok(identity.clone());
        }
        let get = |key: &'static str| async move {
            let cmd = command()
                .current_dir(self.dir.path())
                .args(["config", "--global", "--no-includes", "--get", key])
                .stdin(Stdio::null())
                .output();
            let out = tokio::time::timeout(std::time::Duration::from_secs(5), cmd)
                .await
                .map_err(|_| IDENTITY)?
                .map_err(|_| IDENTITY)?;
            let s = std::str::from_utf8(&out.stdout)
                .map_err(|_| IDENTITY)?
                .trim();
            if !out.status.success()
                || s.is_empty()
                || s.len() > 256
                || s.chars().any(char::is_control)
            {
                return Err(IDENTITY);
            }
            Ok(s.to_owned())
        };
        Ok((get("user.name").await?, get("user.email").await?))
    }

    pub(crate) async fn publish(
        &self,
        c: &Config,
        head: Option<&str>,
        sealed: &[u8],
    ) -> Result<String> {
        let (name, email) = self.identity().await?;
        let blob = oid(&self.run(&["hash-object", "-w", "--stdin"], sealed).await?)?;
        let tree = oid(&self
            .run(
                &["mktree"],
                format!("100644 blob {blob}\tcollection.enc\n").as_bytes(),
            )
            .await?)?;
        let author = format!("user.name={name}");
        let address = format!("user.email={email}");
        let mut args = vec!["-c", &author, "-c", &address, "commit-tree", &tree];
        if let Some(parent) = head {
            args.extend(["-p", parent]);
        }
        let next = oid(&self
            .run(&args, b"chore: sync encrypted collection\n")
            .await?)?;
        // Never push an orphan on top of existing history or retry a rejected write.
        self.run(
            &[
                "push",
                "--porcelain",
                &c.remote,
                &format!("{next}:{}", c.reference),
            ],
            &[],
        )
        .await
        .map_err(|_| "Push rejected. Check permissions or sync again")?;
        Ok(next)
    }
}
