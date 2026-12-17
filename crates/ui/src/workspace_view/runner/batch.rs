//! Run a trusted Postman collection with the desktop HTTP scheduler, without a window.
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
    pub variables: HashMap<String, String>,
}

pub struct Report {
    pub tests: usize,
    pub failures: usize,
    pub junit: String,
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

fn prepare(bytes: &[u8], options: Options) -> Result<Plan, &'static str> {
    if bytes.len() > 16 * 1024 * 1024
        || !(1..=32).contains(&options.concurrency)
        || !(1..=3600).contains(&options.timeout_seconds)
    {
        return Err("Check file size, timeout and concurrency");
    }
    let origin = Url::parse(&options.origin).map_err(|_| "Invalid origin")?;
    if !matches!(origin.scheme(), "http" | "https")
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.path() != "/"
        || origin.query().is_some()
        || origin.fragment().is_some()
    {
        return Err("Use a server origin without credentials or path");
    }
    let mut ws = migration::batch_collection(bytes)?;
    let mut env = ws
        .environments
        .pop()
        .unwrap_or_else(|| Environment::new("CI"));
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
    let mut requests = Vec::new();
    targets(ws.collections, &mut requests);
    let checks = insomnia_plugin_host::Checks::http(&options.status, &options.media_type)?;
    for item in &requests {
        let r = &item.request;
        if !matches!(
            r.method,
            SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
        ) && !options.allow_writes
        {
            return Err("Potential write blocked. Review the collection and pass --allow-writes");
        }
        let req = RequestPreparation::prepare(r, Some(&env))
            .map_err(|_| "Missing, disabled or malformed variable")?;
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
    }
    Ok(Plan {
        workspace: ws.id,
        env: Some(env),
        parallel: options.concurrency,
        timeout: Duration::from_secs(options.timeout_seconds),
        checks: Arc::new(checks),
        order: (0..requests.len()).collect(),
        targets: Arc::new(requests),
        ..Default::default()
    })
}

fn report(mut rows: Vec<engine::Record>) -> Report {
    rows.sort_unstable_by_key(|r| r.number);
    let tests = rows.len();
    let failures = rows.iter().filter(|r| !r.success).count();
    let mut junit =
        format!("<testsuite name=\"RustSomnia\" tests=\"{tests}\" failures=\"{failures}\">\n");
    for r in rows {
        // Collection labels, addresses and server errors can all contain secrets.
        let _ = write!(
            junit,
            "  <testcase name=\"request-{}\" time=\"{:.3}\">",
            r.number,
            r.elapsed_ms as f64 / 1000.
        );
        if !r.success {
            let reason = r
                .status
                .map(|s| format!("HTTP {s} failed checks"))
                .unwrap_or_else(|| "Transport error or timeout".into());
            let _ = write!(junit, "<failure message=\"{reason}\"/>");
        }
        junit.push_str("</testcase>\n");
    }
    junit.push_str("</testsuite>\n");
    Report {
        tests,
        failures,
        junit,
    }
}

/// Validate the entire plan before the first send. The caller supplies an isolated service.
pub async fn run(
    services: SharedServices,
    bytes: &[u8],
    options: Options,
) -> Result<Report, &'static str> {
    let plan = prepare(bytes, options)?;
    let total = plan.order.len();
    let (_control, paused) = watch::channel(false);
    let (tx, mut rx) = mpsc::channel(128);
    let send = engine::run(services, Arc::new(plan), paused, tx);
    let receive = async move {
        let mut rows = Vec::with_capacity(total);
        while let Some(out) = rx.recv().await {
            rows.push(out.record);
        }
        rows
    };
    let (result, rows) = tokio::join!(send, receive);
    result?;
    if rows.len() != total {
        return Err("Incomplete run");
    }
    Ok(report(rows))
}
