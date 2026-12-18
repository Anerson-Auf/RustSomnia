use super::{Api, Config, FAILED, FORMAT, KEY, LIMIT, MIB, Result, Source, variables};
use reqwest::{
    Method,
    header::{CONTENT_TYPE, ETAG, HeaderValue, IF_MATCH},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use insomnia_ui::bridge::cloud::{
    Action, Change, Choices, Job, Response, Review, Row, Side, Stamp,
};
use ring::digest::{self, SHA256};

#[path = "merge.rs"]
mod merge;
use merge::Choice;

const USAGE: &str = "Use --postman-sync MANIFEST MIRROR [--apply] [--allow-writes] [--allow-deletions] [--resolve [RESOURCE=]local|remote] [--watch SECONDS]";
const INVALID: &str = "Invalid mirror or Postman resource identity";
const IO: &str = "Cannot access the Postman mirror or its state";
const CHANGED: &str = "A local or remote document changed during sync. Review the new plan";
const MAX: usize = 24 * MIB;
const UPLOAD: &str = "Review the sync plan and add --allow-writes to upload changes";
const REMOVE: &str = "Review removals and add --allow-deletions to apply them";

#[derive(Default)]
struct Options {
    apply: bool,
    writes: bool,
    deletions: bool,
    choice: Choice,
    by_resource: BTreeMap<String, Choice>,
    interval: Option<u64>,
    expected: Option<Stamp>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut o = Self::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--apply" if !o.apply => o.apply = true,
                "--allow-writes" if !o.writes => o.writes = true,
                "--allow-deletions" if !o.deletions => o.deletions = true,
                "--resolve" if o.choice == Choice::Stop => {
                    let value = args.next().ok_or(USAGE)?;
                    let (name, side) = value
                        .rsplit_once('=')
                        .map_or((None, value.as_str()), |(n, s)| (Some(n), s));
                    let choice = match side {
                        "local" => Choice::Local,
                        "remote" => Choice::Remote,
                        _ => return Err(USAGE),
                    };
                    if let Some(name) = name {
                        if name.is_empty()
                            || o.by_resource.insert(name.to_owned(), choice).is_some()
                        {
                            return Err(USAGE);
                        }
                    } else if o.by_resource.is_empty() {
                        o.choice = choice;
                    } else {
                        return Err(USAGE);
                    }
                }
                "--watch" if o.interval.is_none() => {
                    let n = args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?;
                    if !(30..=86400).contains(&n) {
                        return Err(USAGE);
                    }
                    o.interval = Some(n);
                }
                _ => return Err(USAGE),
            }
        }
        if o.deletions && !o.writes
            || o.interval.is_some()
                && (!o.apply || o.choice != Choice::Stop || !o.by_resource.is_empty())
        {
            return Err(USAGE);
        }
        Ok(o)
    }
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Mirror {
    binding: Value,
    resources: BTreeMap<String, Value>,
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn regular(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_file() => Ok(true),
        Ok(_) => Err(IO),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(IO),
    }
}

fn read(path: &Path) -> Result<Option<Mirror>> {
    if !regular(path)? {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    if bytes.len() > MAX {
        return Err(LIMIT);
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| INVALID)
}

fn save(path: &Path, expected: Option<&Mirror>, next: &Mirror) -> Result<()> {
    if expected == Some(next) {
        return Ok(());
    }
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| IO)?;
    let bytes = serde_json::to_vec_pretty(next).map_err(|_| INVALID)?;
    if bytes.len() > MAX {
        return Err(LIMIT);
    }
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| IO)?;
    if read(path)?.as_ref() != expected {
        return Err(CHANGED);
    }
    if expected.is_some() {
        file.persist(path).map_err(|_| IO)?;
    } else {
        file.persist_noclobber(path).map_err(|_| IO)?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Collection,
    Environment,
    Globals,
    Package,
}

struct Resource<'a> {
    kind: Kind,
    id: &'a str,
    name: &'a str,
    path: String,
}

fn resources(config: &Config) -> Result<Vec<Resource<'_>>> {
    let mut out = vec![Resource {
        kind: Kind::Collection,
        id: &config.collection,
        name: "collection",
        path: format!("collections/{}", config.collection),
    }];
    if let Some(id) = &config.environment {
        out.push(Resource {
            kind: Kind::Environment,
            id,
            name: "environment",
            path: format!("environments/{id}"),
        });
    }
    if let Some(id) = &config.globals {
        out.push(Resource {
            kind: Kind::Globals,
            id,
            name: "globals",
            path: format!("workspaces/{id}/global-variables"),
        });
    }
    let mut seen = BTreeSet::new();
    for (name, id) in &config.packages {
        if !seen.insert(id.to_ascii_lowercase()) {
            return Err("Use one alias per Postman package");
        }
        out.push(Resource {
            kind: Kind::Package,
            id,
            name,
            path: format!("packages/{id}"),
        });
    }
    Ok(out)
}

fn items<'a>(rows: &'a Value, ids: &mut BTreeSet<&'a str>) -> Result<()> {
    for row in rows.as_array().ok_or(INVALID)? {
        if !row.is_object()
            || (!row["request"].is_object()
                && !row["request"].is_string()
                && !row["item"].is_array())
        {
            return Err(INVALID);
        }
        if let Some(id) = row.get("id")
            && !ids.insert(id.as_str().filter(|s| !s.is_empty()).ok_or(INVALID)?)
        {
            return Err(INVALID);
        }
        if let Some(children) = row.get("item") {
            items(children, ids)?;
        }
    }
    Ok(())
}

impl Resource<'_> {
    fn limit(&self) -> usize {
        if self.kind == Kind::Collection {
            16 * MIB
        } else {
            MIB
        }
    }

    fn matches_id(&self, id: &str) -> bool {
        !id.is_empty()
            && (self.id == id
                || self.id.split_once('-').is_some_and(|(owner, key)| {
                    !owner.is_empty() && owner.bytes().all(|b| b.is_ascii_digit()) && key == id
                }))
    }

    fn validate(&self, v: &Value) -> Result<()> {
        let object = v.as_object().ok_or(INVALID)?;
        match self.kind {
            Kind::Collection => {
                let info = &v["info"];
                let id = info["_postman_id"].as_str().ok_or(INVALID)?;
                if !self.matches_id(id)
                    || info
                        .get("uid")
                        .is_some_and(|uid| uid != self.id && self.id != id)
                    || !info["name"].is_string()
                {
                    return Err(INVALID);
                }
                items(&v["item"], &mut BTreeSet::new())?;
            }
            Kind::Environment | Kind::Globals => {
                if self.kind == Kind::Environment && !v["name"].is_string() {
                    return Err(INVALID);
                }
                if object.keys().any(|key| {
                    key != "values" && !(key == "name" && self.kind == Kind::Environment)
                }) {
                    return Err(INVALID);
                }
                let mut keys = BTreeSet::new();
                for field in v["values"].as_array().ok_or(INVALID)? {
                    if !keys.insert(
                        field["key"]
                            .as_str()
                            .filter(|k| !k.is_empty())
                            .ok_or(INVALID)?,
                    ) {
                        return Err(INVALID);
                    }
                }
            }
            Kind::Package => {
                if object
                    .keys()
                    .any(|key| !matches!(key.as_str(), "description" | "script"))
                    || !v["script"].is_string()
                    || !(v["description"].is_string() || v["description"].is_null())
                {
                    return Err(INVALID);
                }
            }
        }
        if serde_json::to_vec(v).map_err(|_| INVALID)?.len() > self.limit() {
            return Err(LIMIT);
        }
        Ok(())
    }

    async fn fetch(&self, api: &Api<'_>) -> Result<(Value, Option<HeaderValue>)> {
        let res = api
            .client
            .get(format!("{}/{}", api.base, self.path))
            .header("X-API-Key", api.key.clone())
            .send()
            .await
            .map_err(|_| FAILED)?;
        let tag = res
            .headers()
            .get(ETAG)
            .filter(|v| v.as_bytes().starts_with(b"\"") && v.as_bytes().ends_with(b"\""))
            .cloned();
        let data = Api::decode(res, self.limit()).await?;
        let v = match self.kind {
            Kind::Collection => data["collection"].clone(),
            Kind::Environment => {
                let env = &data["environment"];
                let id = env["id"].as_str().ok_or(FORMAT)?;
                if !self.matches_id(id)
                    || env
                        .get("uid")
                        .is_some_and(|uid| uid != self.id && self.id != id)
                {
                    return Err(FORMAT);
                }
                json!({"name":env["name"],"values":env["values"]})
            }
            Kind::Globals => json!({"values":data["values"]}),
            Kind::Package => {
                let package = data.get("data").unwrap_or(&data);
                if package["id"] != self.id {
                    return Err(FORMAT);
                }
                json!({"description":package["description"],"script":package["script"]})
            }
        };
        self.validate(&v)?;
        Ok((v, tag))
    }

    fn payload(&self, next: &Value, old: &Value) -> Result<Value> {
        Ok(match self.kind {
            Kind::Collection => json!({"collection":next}),
            Kind::Environment | Kind::Globals => {
                // A masked secret cannot safely be round-tripped through a full replacement.
                for field in next["values"].as_array().ok_or(INVALID)? {
                    if (field["type"] == "secret" || field["secret"] == true)
                        && field["value"]
                            .as_str()
                            .is_none_or(|v| v.chars().all(|c| matches!(c, '*' | '•')))
                    {
                        return Err("Supply the unmasked shared secret before replacing variables");
                    }
                }
                if self.kind == Kind::Environment {
                    json!({"environment":next})
                } else {
                    next.clone()
                }
            }
            Kind::Package => {
                let mut patch = json!({});
                for key in ["description", "script"] {
                    if next[key] != old[key] {
                        patch[key] = next[key].clone();
                    }
                }
                patch
            }
        })
    }
}

// The service can assign identities to new items and update timestamps.
// All supplied request content must survive the round trip.
fn confirmed(want: &Value, got: &Value) -> bool {
    match (want, got) {
        (Value::Object(a), Value::Object(b)) => {
            a.iter().all(|(k, v)| {
                (matches!(k.as_str(), "updatedAt" | "createdAt" | "lastUpdatedBy")
                    && b.contains_key(k))
                    || b.get(k).is_some_and(|x| confirmed(v, x))
            }) && b.keys().all(|k| {
                a.contains_key(k)
                    || matches!(
                        k.as_str(),
                        "id" | "uid" | "_postman_id" | "createdAt" | "updatedAt" | "lastUpdatedBy"
                    )
            })
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(v, w)| confirmed(v, w))
        }
        _ => want == got,
    }
}

fn binding(cfg: &Config) -> Result<Value> {
    serde_json::to_value(cfg).map_err(|_| INVALID)
}

fn validate(mirror: &Mirror, cfg: &Config) -> Result<()> {
    let list = resources(cfg)?;
    if mirror.binding != binding(cfg)? || mirror.resources.len() != list.len() {
        return Err(INVALID);
    }
    for r in list {
        r.validate(mirror.resources.get(r.name).ok_or(INVALID)?)?;
    }
    Ok(())
}

pub fn local(path: &Path, allow_scripts: bool) -> Result<Source> {
    let doc = read(path)?.ok_or(IO)?;
    let config = Config::parse(&serde_json::to_vec(&doc.binding).map_err(|_| INVALID)?)?;
    validate(&doc, &config)?;
    let mut source = Source::default();
    for r in resources(&config)? {
        let v = &doc.resources[r.name];
        match r.kind {
            Kind::Collection => source.collection = serde_json::to_vec(v).map_err(|_| INVALID)?,
            Kind::Environment => source.environment = variables(v)?,
            Kind::Globals => source.globals = variables(v)?,
            Kind::Package => {
                if !allow_scripts {
                    return Err("Postman packages require --allow-scripts");
                }
                source.packages.insert(
                    r.name.into(),
                    v["script"].as_str().ok_or(INVALID)?.to_owned(),
                );
            }
        }
    }
    Ok(source)
}

struct WritePlan<'a> {
    resource: Resource<'a>,
    previous: Value,
    body: Vec<u8>,
}

impl WritePlan<'_> {
    async fn push(&self, api: &Api<'_>, next: &Value) -> Result<Value> {
        let r = &self.resource;
        let (current, etag) = r.fetch(api).await?;
        if current != self.previous {
            return Err(CHANGED);
        }
        let (method, mime) = if r.kind == Kind::Package {
            (Method::PATCH, "application/merge-patch+json")
        } else {
            (Method::PUT, "application/json")
        };
        let mut req = api
            .client
            .request(method, format!("{}/{}", api.base, r.path))
            .header("X-API-Key", api.key.clone())
            .header(CONTENT_TYPE, mime)
            .body(self.body.clone());
        if let Some(tag) = etag {
            req = req.header(IF_MATCH, tag);
        }
        let reply = req.send().await.map_err(|_| FAILED)?;
        Api::decode(reply, r.limit()).await?;
        let (actual, _) = r.fetch(api).await?;
        if !confirmed(next, &actual) {
            return Err("Postman returned different content after saving. Inspect both copies");
        }
        Ok(actual)
    }
}

async fn reconcile(api: &Api<'_>, cfg: &Config, opts: &Options, path: &Path) -> Result<()> {
    let report = sync(api, cfg, opts, path).await?;
    for row in &report.rows {
        let action = match row.change {
            Change::Conflict => {
                eprintln!("Conflict in {}", row.name);
                continue;
            }
            Change::Merge => "merge and upload",
            Change::Upload => "upload",
            Change::Download => "download",
            Change::Unchanged => "unchanged",
        };
        println!(
            "{}  {action}{}",
            row.name,
            if row.removes {
                " (includes removals)"
            } else {
                ""
            }
        );
    }
    if report.rows.iter().any(|r| r.change == Change::Conflict) {
        return Err(merge::CONFLICT);
    }
    Ok(())
}

fn fingerprint(value: &impl Serialize) -> Result<Stamp> {
    let bytes = serde_json::to_vec(value).map_err(|_| INVALID)?;
    Ok(digest::digest(&SHA256, &bytes).as_ref().try_into().unwrap())
}

async fn sync(api: &Api<'_>, cfg: &Config, opts: &Options, path: &Path) -> Result<Review> {
    let baseline = sibling(path, ".base");
    let base = read(&baseline)?;
    let local = read(path)?;
    if local.is_none() && base.is_some() {
        return Err("Missing local mirror. Restore it or choose a new path");
    }
    for doc in base.iter().chain(local.iter()) {
        validate(doc, cfg)?;
    }
    let mut next = Mirror {
        binding: binding(cfg)?,
        resources: BTreeMap::new(),
    };
    let mut report = Review::default();
    let mut digest = digest::Context::new(&SHA256);
    digest.update(&fingerprint(&next.binding)?);
    digest.update(&fingerprint(&base)?);
    digest.update(&fingerprint(&local)?);
    let mut pending = Vec::new();
    let mut deletions = false;
    let mut conflicts = false;
    let selected = resources(cfg)?;
    if opts
        .by_resource
        .keys()
        .any(|name| !selected.iter().any(|r| r.name == name))
    {
        return Err("Unknown Postman resource in --resolve");
    }
    for resource in selected {
        let (remote, _) = resource.fetch(api).await?;
        digest.update(&fingerprint(&remote)?);
        let name = resource.name;
        let original = base.as_ref().map(|b| &b.resources[name]);
        let edited = local.as_ref().map(|d| &d.resources[name]);
        let choice = opts.by_resource.get(name).copied().unwrap_or(opts.choice);
        let candidate = match merge::merge(original, edited, Some(&remote), "", choice) {
            Err(merge::CONFLICT) => {
                report.rows.push(Row {
                    name: name.into(),
                    change: Change::Conflict,
                    removes: false,
                });
                conflicts = true;
                continue;
            }
            result => result?.ok_or(INVALID)?,
        };
        resource.validate(&candidate)?;
        let upload = candidate != remote;
        let download = edited != Some(&candidate);
        let removes = upload && merge::removed(&remote, &candidate, "");
        let change = match (upload, download) {
            (true, true) => Change::Merge,
            (true, false) => Change::Upload,
            (false, true) => Change::Download,
            (false, false) => Change::Unchanged,
        };
        report.rows.push(Row {
            name: name.into(),
            change,
            removes,
        });
        if upload {
            deletions |= removes;
            let body =
                serde_json::to_vec(&resource.payload(&candidate, &remote)?).map_err(|_| INVALID)?;
            pending.push(WritePlan {
                resource,
                previous: remote,
                body,
            });
        }
        next.resources.insert(name.to_owned(), candidate);
    }
    if conflicts {
        return if opts.apply {
            Err(merge::CONFLICT)
        } else {
            Ok(report)
        };
    }
    // Require a new review if either copy, the baseline or the proposed result changed.
    digest.update(&fingerprint(&next)?);
    report.stamp = digest.finish().as_ref().try_into().unwrap();
    if opts.expected.is_some_and(|stamp| stamp != report.stamp) {
        return Err(CHANGED);
    }
    if serde_json::to_vec_pretty(&next).map_err(|_| INVALID)?.len() > MAX {
        return Err(LIMIT);
    }
    if !opts.apply {
        return Ok(report);
    }
    if !pending.is_empty() && !opts.writes {
        return Err(UPLOAD);
    }
    if deletions && !opts.deletions {
        return Err(REMOVE);
    }
    // Finish validation for every resource before the first irreversible call.
    for plan in pending {
        if read(path)? != local || read(&baseline)? != base {
            return Err(CHANGED);
        }
        let value = next.resources.get_mut(plan.resource.name).ok_or(INVALID)?;
        *value = plan.push(api, value).await?;
    }
    save(path, local.as_ref(), &next)?;
    save(&baseline, base.as_ref(), &next)?;
    Ok(report)
}

fn lock(path: &Path) -> Result<File> {
    let p = sibling(path, ".lock");
    regular(&p)?;
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(p)
        .map_err(|_| IO)?;
    file.try_lock()
        .map_err(|_| "Postman mirror is already in use")?;
    Ok(file)
}

fn resolutions(choices: Choices) -> BTreeMap<String, Choice> {
    choices
        .into_iter()
        .map(|(name, side)| {
            (
                name,
                match side {
                    Side::Local => Choice::Local,
                    Side::Remote => Choice::Remote,
                },
            )
        })
        .collect()
}

fn online(action: Action) -> Result<Options> {
    let mut opts = Options::default();
    match action {
        Action::Preview(choices) => opts.by_resource = resolutions(choices),
        Action::Apply {
            stamp,
            choices,
            uploads,
            removals,
        } => {
            opts.apply = true;
            opts.expected = Some(stamp);
            opts.by_resource = resolutions(choices);
            opts.writes = uploads;
            opts.deletions = uploads && removals;
        }
        Action::Watch { uploads } => {
            opts.apply = true;
            opts.writes = uploads;
        }
        _ => return Err(INVALID),
    }
    Ok(opts)
}

fn edit(cfg: &Config, path: &Path, update: Option<(Stamp, String)>) -> Result<Response> {
    let _lock = update.is_some().then(|| lock(path)).transpose()?;
    let doc = read(path)?.ok_or(IO)?;
    validate(&doc, cfg)?;
    let stamp = fingerprint(&doc)?;
    if let Some((expected, text)) = update {
        if stamp != expected {
            return Err(CHANGED);
        }
        if text.len() > MAX {
            return Err(LIMIT);
        }
        let next: Mirror = serde_json::from_str(&text).map_err(|_| INVALID)?;
        validate(&next, cfg)?;
        save(path, Some(&doc), &next)?;
        return Ok(Response::Saved);
    }
    let text = serde_json::to_string_pretty(&doc).map_err(|_| INVALID)?;
    if text.len() > MAX {
        return Err(LIMIT);
    }
    Ok(Response::Editor { stamp, text })
}

pub(crate) async fn desktop(job: Job) -> Result<Response> {
    let Job {
        manifest,
        path,
        key,
        action,
    } = job;
    if !path.is_absolute() || path.file_name().is_none() {
        return Err("Choose an absolute path for the mirror");
    }
    if manifest.len() > 64 * 1024 {
        return Err(super::INVALID);
    }
    let cfg = Config::parse(manifest.as_bytes())?;
    let opts = match action {
        Action::Edit => return edit(&cfg, &path, None),
        Action::Save { stamp, text } => return edit(&cfg, &path, Some((stamp, text))),
        other => online(other)?,
    };
    let key = if key.is_empty() {
        std::env::var("POSTMAN_API_KEY").map_err(|_| KEY)?
    } else {
        key
    };
    let api = Api::new(cfg.region.base(), &key)?;
    let _lock = opts.apply.then(|| lock(&path)).transpose()?;
    let plan = match sync(&api, &cfg, &opts, &path).await {
        Err(merge::CONFLICT | UPLOAD | REMOVE) if opts.apply && opts.expected.is_none() => {
            return Err("Auto sync paused. Review the changes manually.");
        }
        other => other?,
    };
    Ok(if opts.apply {
        Response::Synced(plan)
    } else {
        Response::Preview(plan)
    })
}

pub async fn synchronize(mut args: impl Iterator<Item = String>) -> Result<bool> {
    let manifest = args.next().ok_or(USAGE)?;
    let path = PathBuf::from(args.next().ok_or(USAGE)?);
    let options = Options::parse(args)?;
    let mut bytes = Vec::new();
    File::open(manifest)
        .and_then(|f| f.take(65537).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read input file")?;
    if bytes.len() > 65536 {
        return Err("Input file too large");
    }
    let cfg = Config::parse(&bytes)?;
    let key = std::env::var("POSTMAN_API_KEY").map_err(|_| KEY)?;
    let api = Api::new(cfg.region.base(), &key)?;
    let _lock = options.apply.then(|| lock(&path)).transpose()?;
    loop {
        reconcile(&api, &cfg, &options, &path).await?;
        let Some(seconds) = options.interval else {
            return Ok(true);
        };
        tokio::time::sleep(Duration::from_secs(seconds)).await;
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
