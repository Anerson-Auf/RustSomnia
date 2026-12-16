//! Only the installed Windows client has a release verification key.
//! Version, platform and file digest are all covered by the publisher signature.
use ring::{digest, signature};
use semver::Version;
use serde_json::Value;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const LATEST: &str = "https://api.github.com/repos/Anerson-Auf/Rustsomnia/releases/latest";
const DOWNLOAD: &str = "https://github.com/Anerson-Auf/Rustsomnia/releases/download";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const INVALID: &str = "Invalid release metadata";
const LIMIT: usize = 256 * 1024 * 1024;

fn directory() -> Result<PathBuf, String> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|p| p.to_owned()))
        .filter(|p| {
            cfg!(all(windows, target_arch = "x86_64")) && p.join("update-key.der").is_file()
        })
        .ok_or_else(|| "Install Rustsomnia for Windows x64 to enable updates".into())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn state() -> Result<PathBuf, String> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LocalAppData")?)
            .join("Rustsomnia")
            .join("Updates"),
    )
}
pub async fn postpone(version: String) -> Result<(), String> {
    let dir = state()?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(dir.join("later"), format!("{version} {}", now() + 86400))
        .await
        .map_err(|e| e.to_string())
}
fn asset(v: &Version) -> String {
    format!("Rustsomnia-{v}-windows-x64-setup.exe")
}
fn newer(tag: &str) -> Result<Option<Version>, String> {
    let v = Version::parse(tag.strip_prefix('v').ok_or(INVALID)?).map_err(|_| INVALID)?;
    Ok((v.pre.is_empty()
        && v.build.is_empty()
        && v > Version::parse(CURRENT).expect("package version"))
    .then_some(v))
}
async fn download(url: &str, max: usize) -> Result<Vec<u8>, String> {
    let mut res = reqwest::Client::builder()
        .https_only(true)
        .user_agent(concat!("Rustsomnia/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(if max == LIMIT { 300 } else { 15 }))
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .await
        .map_err(|_| "Could not connect to GitHub")?;
    if res.status() == 404 && url == LATEST {
        return Ok(Vec::new());
    }
    if !res.status().is_success() {
        return Err(format!("GitHub returned {}", res.status()));
    }
    let mut data = Vec::new();
    while let Some(bytes) = res.chunk().await.map_err(|_| "Download interrupted")? {
        if data.len() + bytes.len() > max {
            return Err("Release asset too large".into());
        }
        data.extend_from_slice(&bytes);
    }
    Ok(data)
}
pub async fn check(manual: bool) -> Result<Option<String>, String> {
    directory()?;
    // Only retire a previously staged installer, never arbitrary cache entries.
    if let Ok(cache) = state()
        && let Ok(value) = tokio::fs::read_to_string(cache.join("staged")).await
        && let Ok(id) = uuid::Uuid::parse_str(&value)
    {
        let _ = tokio::fs::remove_file(cache.join(format!("Rustsomnia-{id}.exe"))).await;
    }
    let bytes = download(LATEST, 2 * 1024 * 1024).await?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let metadata: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
    if metadata["draft"] != false || metadata["prerelease"] != false {
        return Ok(None);
    }
    let Some(v) = newer(metadata["tag_name"].as_str().ok_or(INVALID)?)? else {
        return Ok(None);
    };
    let assets = metadata["assets"].as_array().ok_or(INVALID)?;
    let name = asset(&v);
    for expected in [name.clone(), format!("{name}.sig")] {
        if !assets
            .iter()
            .any(|a| a["name"].as_str() == Some(expected.as_str()) && a["state"] == "uploaded")
        {
            return Err("The release does not have a signed Windows installer yet".into());
        }
    }
    if !manual
        && let Ok(value) = tokio::fs::read_to_string(state()?.join("later")).await
        && let Some((tag, time)) = value.split_once(' ')
        && tag == v.to_string()
        && time.parse::<u64>().unwrap_or_default() > now()
    {
        return Ok(None);
    }
    Ok(Some(v.to_string()))
}
fn verify(v: &Version, key: &[u8], data: &[u8], sig: &[u8]) -> Result<(), String> {
    let hash = digest::digest(&digest::SHA256, data);
    let hex: String = hash
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let payload = format!("Rustsomnia/windows-x64/{v}/{hex}");
    signature::UnparsedPublicKey::new(&signature::RSA_PKCS1_2048_8192_SHA256, key)
        .verify(payload.as_bytes(), sig)
        .map_err(|_| "Installer signature check failed. Update stopped.".into())
}
pub async fn install(version: String) -> Result<(), String> {
    let dir = directory()?;
    let key = tokio::fs::read(dir.join("update-key.der"))
        .await
        .map_err(|e| e.to_string())?;
    let v = newer(&format!("v{version}"))?.ok_or(INVALID)?;
    let url = format!("{DOWNLOAD}/v{v}/{}", asset(&v));
    let sig = download(&format!("{url}.sig"), 1024).await?;
    let data = download(&url, LIMIT).await?;
    verify(&v, &key, &data, &sig)?;
    let cache = state()?;
    tokio::fs::create_dir_all(&cache)
        .await
        .map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4();
    let path = cache.join(format!("Rustsomnia-{id}.exe"));
    let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
    if let Err(e) = std::io::Write::write_all(&mut file, &data).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(e.to_string());
    }
    drop(file);
    drop(data);
    tokio::fs::write(cache.join("staged"), id.to_string())
        .await
        .map_err(|e| e.to_string())?;
    // Re-check the actual file and deny writes/deletion through process creation.
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut staged = options.open(&path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut staged, &mut bytes).map_err(|e| e.to_string())?;
    verify(&v, &key, &bytes, &sig)?;
    let mut cmd = std::process::Command::new(&path);
    cmd.current_dir(&cache)
        .args(["/SILENT", "/SP-", "/NORESTART", "/RUSTSOMNIAUPDATE=1"])
        .arg(format!("/DIR={}", dir.display()))
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable_newer_tags() {
        assert_eq!(newer(&format!("v{CURRENT}")).unwrap(), None);
        assert!(newer("v999.0.0-beta.1").unwrap().is_none());
        assert!(newer("v999.0.0/other").is_err());
        assert!(newer("v999.0.0").unwrap().is_some());
    }
    #[test]
    fn refuses_unsigned_executable() {
        assert!(verify(&Version::new(1, 2, 3), b"bad key", b"exe", &[]).is_err());
    }
}
