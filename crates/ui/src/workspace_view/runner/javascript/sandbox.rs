use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy)]
pub struct Bundle {
    pub url: &'static str,
    hash: &'static str,
    member: &'static [u8],
}

const SDK: Bundle = Bundle {
    url: "https://registry.npmjs.org/postman-sandbox/-/postman-sandbox-6.9.0.tgz",
    hash: "d3a23945a4d2f3b0da08b65bda79dc992863f0193fe239c9f8eab7bb26a8c2f3",
    member: b"package/.cache/bootcode.browser.js\0",
};
pub(super) const HANDLEBARS: Bundle = Bundle {
    url: "https://registry.npmjs.org/handlebars/-/handlebars-4.7.10.tgz",
    hash: "14f356e6cadb5b064a156d2b39dd843abba8f4b1a38ee036935adecc1a13ad9f",
    member: b"package/dist/handlebars.min.js\0",
};
pub(super) const DOM: Bundle = Bundle {
    url: "https://registry.npmjs.org/linkedom/-/linkedom-0.18.15.tgz",
    hash: "8497b257d8d2960b38639345452c1f91ae191b236d075441941e900a93ca3c3a",
    member: b"package/worker.js\0",
};
pub const POSTMAN_BUNDLES: [Bundle; 3] = [HANDLEBARS, DOM, SDK];
pub const MAX_ARCHIVE: usize = 2 * 1024 * 1024;
const INVALID: &str = "Invalid Postman sandbox archive";

fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("RUSTSOMNIA_POSTMAN_SANDBOX") {
        return Some(PathBuf::from(path));
    }
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(not(windows))]
    let base = PathBuf::from(std::env::var_os("HOME")?).join(".local/share");
    Some(base.join("RustSomnia/postman-sandbox-6.9.0.tgz"))
}

pub(in crate::workspace_view::runner) fn installed() -> Result<Option<PathBuf>, &'static str> {
    let Some(path) = path() else { return Ok(None) };
    if path.try_exists().map_err(|_| INVALID)? {
        Ok(Some(path))
    } else if std::env::var_os("RUSTSOMNIA_POSTMAN_SANDBOX").is_some() {
        Err("Missing Postman sandbox archive")
    } else {
        Ok(None)
    }
}

impl Bundle {
    pub(super) fn location(self, sdk: &Path) -> PathBuf {
        if self.hash == SDK.hash {
            sdk.to_owned()
        } else {
            sdk.with_file_name(self.url.rsplit('/').next().unwrap())
        }
    }

    pub fn install(self, bytes: &[u8]) -> Result<(), &'static str> {
        unpack(bytes, self)?;
        let path = self.location(&path().ok_or("Missing application data directory")?);
        let error = "Cannot install the Postman sandbox. Check the directory and existing file";
        if path.exists() {
            self.read(&path)?;
            return Ok(());
        }
        let dir = path.parent().ok_or(error)?;
        std::fs::create_dir_all(dir).map_err(|_| error)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| error)?;
        std::io::Write::write_all(&mut tmp, bytes).map_err(|_| error)?;
        tmp.persist_noclobber(path).map_err(|_| error)?;
        Ok(())
    }

    pub(super) fn read(self, path: &Path) -> Result<String, &'static str> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MAX_ARCHIVE as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| INVALID)?;
        unpack(&bytes, self)
    }
}

pub fn verify_postman() -> Result<(), &'static str> {
    let path = installed()?.ok_or("Install the Postman sandbox before loading dataset views")?;
    load(&path).map(drop)
}

pub(super) fn load(path: &Path) -> Result<String, &'static str> {
    SDK.read(path)
}

fn unpack(bytes: &[u8], bundle: Bundle) -> Result<String, &'static str> {
    if bytes.len() > MAX_ARCHIVE || format!("{:x}", Sha256::digest(bytes)) != bundle.hash {
        return Err(INVALID);
    }
    // Read that member in memory. Never unpack paths or run package scripts.
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(6 * 1024 * 1024)
        .read_to_end(&mut tar)
        .map_err(|_| INVALID)?;
    let mut rest = tar.as_slice();
    while let Some(header) = rest.get(..512) {
        let size = std::str::from_utf8(&header[124..136]).map_err(|_| INVALID)?;
        let size = usize::from_str_radix(size.trim_matches([' ', '\0']), 8).map_err(|_| INVALID)?;
        if size > rest.len() {
            return Err(INVALID);
        }
        if header.starts_with(bundle.member) {
            let code = std::str::from_utf8(rest.get(512..512 + size).ok_or(INVALID)?)
                .map_err(|_| INVALID)?;
            if bundle.hash != SDK.hash {
                return Ok(code.to_owned());
            }
            let json = code
                .trim()
                .strip_prefix("module.exports=c=>c(null,")
                .and_then(|s| s.strip_suffix(')'))
                .ok_or(INVALID)?;
            return serde_json::from_str(json).map_err(|_| INVALID);
        }
        rest = rest
            .get(512 + size.next_multiple_of(512)..)
            .ok_or(INVALID)?;
    }
    Err(INVALID)
}

#[test]
fn rejects_unpinned_code_before_decompression() {
    for bundle in POSTMAN_BUNDLES {
        assert_eq!(unpack(b"wrong archive", bundle), Err(INVALID));
    }
}
