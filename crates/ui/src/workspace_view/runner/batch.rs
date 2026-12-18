//! Run a trusted Postman collection with the desktop HTTP scheduler, without a window.
pub use super::javascript::datasets::Dataset;
pub use super::javascript::events::KafkaScripts;
pub use super::javascript::sandbox::{MAX_ARCHIVE, POSTMAN_BUNDLES, verify_postman};
pub use super::javascript::visualizer::{Frame, Session, needs_web};
#[cfg(windows)]
pub use super::javascript::web::open_web_preview;
use super::*;
use insomnia_application::{
    request_preparation::RequestPreparation, request_validation::RequestValidator,
};
use std::fmt::Write as _;
use url::Url;

pub struct Options {
    pub origin: String,
    pub status: String,
    pub media_type: String,
    pub timeout_seconds: u64,
    pub concurrency: usize,
    pub allow_writes: bool,
    pub skip_postman_scripts: bool,
    pub allow_scripts: bool,
    pub allow_actions: bool,
    pub variables: HashMap<String, String>,
    pub globals: HashMap<String, String>,
    pub vault: HashMap<String, String>,
    pub packages: HashMap<String, String>,
    pub datasets: HashMap<String, Dataset>,
    pub rules: Option<Vec<u8>>,
    pub scenario: Option<Vec<u8>>,
}

pub struct Report {
    pub tests: usize,
    pub skipped_scripts: usize,
    pub failures: usize,
    pub skipped: usize,
    pub junit: String,
    pub visualizations: Vec<(usize, String)>,
    pub interactive: HashMap<usize, String>,
}

fn targets(groups: Vec<Collection>, out: &mut Vec<Target>) {
    for group in groups {
        out.extend(group.requests.into_iter().map(|request| Target {
            request,
            ..Default::default()
        }));
        targets(group.collections, out);
    }
}

impl Options {
    pub fn validate_settings(&self) -> Result<Url, &'static str> {
        if !(1..=32).contains(&self.concurrency) || !(1..=3600).contains(&self.timeout_seconds) {
            return Err("Check file size, timeout and concurrency");
        }
        let origin = Url::parse(&self.origin).map_err(|_| "Invalid origin")?;
        if !matches!(origin.scheme(), "http" | "https")
            || !origin.username().is_empty()
            || origin.password().is_some()
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
        {
            return Err("Use a server origin without credentials or path");
        }
        Ok(origin)
    }
}

fn prepare(bytes: &[u8], mut options: Options) -> Result<(Plan, Vec<String>), &'static str> {
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("Check file size, timeout and concurrency");
    }
    let origin = options.validate_settings()?;
    let (mut ws, scripts, mut imported) =
        migration::batch_collection(bytes, options.skip_postman_scripts, options.allow_scripts)?;
    let mut env = ws
        .environments
        .pop()
        .unwrap_or_else(|| Environment::new("CI"));
    let mut profile = javascript::Profile::from_collection(Some(&env));
    profile.writes = options.allow_writes;
    profile.overrides = options.variables.keys().cloned().collect();
    for (name, value) in &options.globals {
        env.variables
            .entry(name.clone())
            .or_insert_with(|| EnvironmentValue {
                value: value.clone(),
                enabled: true,
                secret: true,
            });
    }
    profile.globals = options.globals;
    profile.vault = options.vault;
    if !options.packages.is_empty() || !options.datasets.is_empty() || !profile.vault.is_empty() {
        if !options.allow_scripts || javascript::sandbox::installed()?.is_none() {
            return Err(
                "Postman packages, datasets and vault bindings require the sandbox and --allow-scripts",
            );
        }
        profile.datasets = options.datasets;
        profile.packages = options
            .packages
            .into_iter()
            .map(|(key, source)| (key, serde_json::json!({"data":source})))
            .collect();
    }
    for (name, value) in options.variables {
        if name.starts_with('$') || name.is_empty() {
            return Err("Invalid input variable");
        }
        env.variables.insert(
            name,
            EnvironmentValue {
                value,
                enabled: true,
                secret: true,
            },
        );
    }
    env.variables.insert(
        "base_url".into(),
        EnvironmentValue {
            value: origin.origin().ascii_serialization(),
            enabled: true,
            secret: false,
        },
    );
    let mut file = options
        .scenario
        .as_deref()
        .map(portable::File::parse)
        .transpose()?;
    if let Some(doc) = &mut file {
        doc.resolve(&ws.collections)?;
    }
    let mut requests = Vec::new();
    targets(ws.collections, &mut requests);
    let mut captures = HashSet::new();
    let mut inputs = None;
    let mut iterations = 1;
    let mut rows = 1;
    let mut interval = Duration::ZERO;
    let mut stop = false;
    if let Some(doc) = file {
        if options.rules.is_some() {
            return Err("Use one scenario or check file");
        }
        let mut index: HashMap<_, _> = requests.into_iter().map(|t| (t.request.id, t)).collect();
        requests = Vec::with_capacity(doc.steps.len());
        for link in doc.steps {
            let mut item = index
                .remove(&link.id.unwrap())
                .ok_or("Scenario request missing")?;
            item.step = link.checks;
            item.delay = Duration::from_millis(link.delay_ms);
            requests.push(item)
        }
        options.concurrency = doc.concurrency;
        options.timeout_seconds = doc.timeout_seconds;
        options.status = doc.status;
        options.media_type = doc.media_type;
        interval = Duration::from_millis(doc.interval_ms);
        stop = doc.stop_on_error;
        iterations = doc.iterations;
        if let Some(table) = doc.data {
            rows = table.rows.len();
            let columns = table.columns.clone();
            inputs = Some(Arc::new(data::Inputs::new(
                Arc::new(table),
                columns,
                requests.len(),
                iterations,
            )?))
        }
    }
    if let Some(bytes) = options.rules {
        if bytes.len() > 1024 * 1024 {
            return Err("Check file exceeds 1 MiB");
        }
        let steps: Vec<scenario::Step> = serde_json::from_slice(&bytes)
            .map_err(|_| "Expected an ordered array of step checks")?;
        if steps.len() != requests.len() || steps.is_empty() {
            return Err("Use exactly one check entry per request");
        }
        for (target, step) in requests.iter_mut().zip(steps) {
            target.step = step;
        }
    }
    for target in &mut requests {
        if let Some(mut hooks) = imported.remove(&target.request.id) {
            let native = &target.step.javascript;
            if hooks.before != native.before {
                hooks.append(true, &native.before);
            }
            if hooks.after != native.after {
                hooks.append(false, &native.after);
            }
            target.step.javascript = hooks;
        }
        let step = &target.step;
        if !step.javascript.empty() && !options.allow_scripts {
            return Err("Review JavaScript and pass --allow-scripts");
        }
        step.validate()?;
        if !step.rules.actions.empty() && !options.allow_actions {
            return Err("Review step actions and pass --allow-actions");
        }
        for name in step.outputs() {
            if name == "base_url" || !captures.insert(name.to_owned()) {
                return Err("Use unique output names other than base_url");
            }
            env.variables.remove(name);
        }
    }
    let scripted = javascript::enabled(&requests, Some(&env))?;
    let chained = scripted || !captures.is_empty();
    if chained && options.concurrency != 1 {
        return Err("Set concurrency to 1 to pass values");
    }
    let fixed = format!("{}/", origin.origin().ascii_serialization());
    let checks = insomnia_plugin_host::Checks::http(&options.status, &options.media_type)?;
    let actions = requests.iter().any(|t| !t.step.rules.actions.empty());
    for row in 0..rows {
        let mut seed = Some(env.clone());
        if let Some(inputs) = &inputs {
            inputs.bind(row * requests.len(), &mut seed);
        }
        let mut preflight = seed.unwrap();
        for item in &requests {
            let r = &item.request;
            if inputs.is_some() {
                data::check_destination(r)?;
            }
            if actions {
                scenario::actions::destination(r)?;
            }
            let mut scoped;
            let bindings = if item.step.rules.actions.before() {
                scoped = preflight.clone();
                item.step.rules.actions.prepare(&mut scoped);
                &scoped
            } else {
                &preflight
            };
            // A later response must not be able to change the server or create a Host override.
            if chained
                && (!(r.url.starts_with("{{base_url}}/") || r.url.starts_with(&fixed))
                    || r.headers
                        .entries
                        .iter()
                        .any(|h| h.enabled && h.name.contains("{{"))
                    || matches!(&r.auth,Some(Auth::ApiKey{location:ApiKeyLocation::Header,key,..}) if key.contains("{{")))
            {
                return Err(
                    "Use a fixed origin or {{base_url}}/ and static header names for chains",
                );
            }
            if !scripted
                && item.step.reference().is_some()
                && item.step.expected_variable(Some(bindings)).is_none()
            {
                return Err("Expected value must come from the environment or an earlier step");
            }
            if !matches!(
                r.method,
                SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
            ) && !options.allow_writes
            {
                return Err(
                    "Potential write blocked. Review the collection and pass --allow-writes",
                );
            }
            let req = if scripted {
                // Script variables are dynamic. Keep the server fixed and revalidate the real request at dispatch.
                let mut probe = bindings.clone();
                let mut left = 128;
                loop {
                    match RequestPreparation::prepare(r,Some(&probe)){
                        Ok(req)=>break req,
                        Err(insomnia_application::request_preparation::PreparationError::MissingVariable(name)) if left>0 && !name.is_empty() && !name.starts_with("row.")=>{
                            probe.variables.insert(name,EnvironmentValue{value:"1".into(),enabled:true,secret:true});
                            left-=1;
                        }
                        _=>return Err("Missing, disabled or malformed variable"),
                    }
                }
            } else {
                RequestPreparation::prepare(r, Some(bindings))
                    .map_err(|_| "Missing, disabled or malformed variable")?
            };
            RequestValidator::validate(&req).map_err(|_| "Invalid request template")?;
            let url = Url::parse(&req.url).map_err(|_| "Invalid request URL")?;
            if url.origin() != origin.origin()
                || !url.username().is_empty()
                || url.password().is_some()
                || req
                    .headers
                    .iter()
                    .any(|h| h.name.eq_ignore_ascii_case("host"))
                || matches!(req.auth,Some(Auth::ApiKey{location:ApiKeyLocation::Header,ref key,..}) if key.eq_ignore_ascii_case("host"))
            {
                return Err(
                    "All requests must use the chosen origin without Host overrides or URL credentials",
                );
            }
            // A placeholder validates later templates without populating the real execution scope.
            for name in item.step.outputs() {
                preflight.variables.insert(
                    name.to_owned(),
                    EnvironmentValue {
                        value: "1".into(),
                        enabled: true,
                        secret: true,
                    },
                );
            }
        }
    }
    Ok((
        Plan {
            profile: Arc::new(profile),
            workspace: ws.id,
            env: Some(env),
            chained,
            stop_on_error: chained || stop,
            interval,
            inputs,
            parallel: options.concurrency,
            timeout: Duration::from_secs(options.timeout_seconds),
            checks: Arc::new(checks),
            order: order(requests.len(), iterations * rows)?.into(),
            targets: Arc::new(requests),
        },
        scripts,
    ))
}

fn report(
    mut rows: Vec<engine::Record>,
    requests: usize,
    targets: &[engine::Target],
    locations: Vec<String>,
) -> Report {
    rows.sort_unstable_by_key(|r| r.number);
    let scripts = locations.len();
    let tests = requests + scripts;
    let missing = tests - rows.len();
    let skipped = missing + rows.iter().filter(|r| r.skipped()).count();
    let failures = rows.iter().filter(|r| !r.success).count();
    let mut junit = format!(
        "<testsuite name=\"RustSomnia\" tests=\"{tests}\" failures=\"{failures}\" skipped=\"{skipped}\">\n"
    );
    for r in rows {
        // Collection labels, addresses and server errors can all contain secrets.
        let _ = write!(
            junit,
            "  <testcase name=\"request-{}\" time=\"{:.3}\">",
            r.number,
            r.elapsed_ms as f64 / 1000.
        );
        if r.skipped() {
            junit.push_str("<skipped message=\"Skipped by script\"/>");
        } else if !r.success {
            let reason = targets[r.target]
                .step
                .failure_detail(&r, |s| s)
                .unwrap_or_else(|| {
                    r.status
                        .map(|s| format!("HTTP {s} failed checks"))
                        .unwrap_or_else(|| "Transport error or timeout".into())
                });
            let _ = write!(junit, "<failure message=\"{reason}\"/>");
        }
        junit.push_str("</testcase>\n");
    }
    for number in tests - missing + 1..=requests {
        let _ = writeln!(
            junit,
            "  <testcase name=\"request-{number}\"><skipped message=\"Earlier step failed\"/></testcase>"
        );
    }
    for (n, location) in locations.iter().enumerate() {
        let index = n + 1;
        let _ = writeln!(
            junit,
            "  <testcase name=\"postman-script-{index}\"><skipped message=\"Unsupported Postman script ({location})\"/></testcase>"
        );
    }
    junit.push_str("</testsuite>\n");
    Report {
        tests: requests,
        skipped_scripts: scripts,
        failures,
        skipped: skipped - scripts,
        junit,
        visualizations: Vec::new(),
        interactive: HashMap::new(),
    }
}

/// Validate the entire plan before the first send. The caller supplies an isolated service.
pub async fn run(
    services: SharedServices,
    bytes: &[u8],
    options: Options,
) -> Result<Report, &'static str> {
    let (plan, scripts) = prepare(bytes, options)?;
    let total = plan.order.len();
    let stop_on_error = plan.stop_on_error;
    let targets = plan.targets.clone();
    let (_control, paused) = watch::channel(false);
    let (tx, mut rx) = mpsc::channel(128);
    let send = engine::run(services, Arc::new(plan), paused, tx);
    let receive = async move {
        let mut rows = Vec::with_capacity(total);
        let mut extra = 0;
        let mut views = Vec::new();
        let mut interactive = HashMap::new();
        while let Some(out) = rx.recv().await {
            extra = out.extra;
            if let Some(html) = out.html {
                views.push((out.record.number, html));
                if let Some(session) = out.interactive {
                    interactive.insert(out.record.number, session);
                }
            }
            rows.push(out.record);
        }
        (rows, total + extra, views, interactive)
    };
    let (result, (rows, total, mut views, interactive)) = tokio::join!(send, receive);
    result?;
    if !complete(&rows, total, stop_on_error) {
        return Err("Incomplete run");
    }
    let mut result = report(rows, total, &targets, scripts);
    views.sort_by_key(|(i, _)| *i);
    result.visualizations = views;
    result.interactive = interactive;
    Ok(result)
}

fn complete(rows: &[engine::Record], total: usize, stop_on_error: bool) -> bool {
    // Already running requests drain after a failure stops the queue.
    rows.len() == total || (stop_on_error && rows.len() < total && rows.iter().any(|r| !r.success))
}

#[test]
fn parallel_stop_reports_the_failure_even_when_a_success_finishes_last() {
    let row = |number, success| engine::Record {
        number,
        target: 0,
        status: Some(if success { 200 } else { 500 }),
        elapsed_ms: 10,
        stream: None,
        bytes: 0,
        issue: None,
        success,
    };
    let rows = vec![row(2, false), row(1, true)];
    assert!(complete(&rows, 3, true));
    assert!(!complete(&rows, 3, false));
    assert!(!complete(&rows[1..], 3, true));
    let result = report(
        rows,
        3,
        &[Target::default()],
        vec!["collection test /event/0".into()],
    );
    assert_eq!(
        (result.failures, result.skipped, result.skipped_scripts),
        (1, 1, 1)
    );
}
