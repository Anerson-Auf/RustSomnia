use insomnia_app::bootstrap::AppContainer;
use insomnia_ui::workspace_view::batch;
use std::{
    io::{Read, Write},
    process::ExitCode,
    sync::Arc,
};

const USAGE: &str = "rustsomnia-run COLLECTION.json --origin URL [--env-file FILE] [--checks FILE | --scenario FILE] [--junit FILE] [--status 2xx] [--content-type MIME] [--timeout SECONDS] [--concurrency N] [--allow-writes] [--allow-actions] [--allow-scripts | --skip-postman-scripts]";

fn read(path: &str, max: u64) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read input file")?;
    if bytes.len() as u64 > max {
        return Err("Input file too large");
    }
    Ok(bytes)
}
async fn run() -> Result<bool, &'static str> {
    let mut args = std::env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    let path = args.next().ok_or(USAGE)?;
    if path == "--help" || path == "-h" {
        println!("{USAGE}");
        return Ok(true);
    }
    let mut options = batch::Options {
        origin: String::new(),
        status: "200-399".into(),
        media_type: String::new(),
        timeout_seconds: 30,
        concurrency: 1,
        allow_writes: false,
        skip_postman_scripts: false,
        allow_scripts: false,
        allow_actions: false,
        variables: Default::default(),
        rules: None,
        scenario: None,
    };
    let mut junit = None;
    let mut seen = std::collections::HashSet::new();
    while let Some(arg) = args.next() {
        if !seen.insert(arg.clone()) {
            return Err(USAGE);
        }
        if arg == "--allow-actions" {
            options.allow_actions = true;
            continue;
        }
        if arg == "--allow-writes" {
            options.allow_writes = true;
            continue;
        }
        if arg == "--allow-scripts" {
            options.allow_scripts = true;
            continue;
        }
        if arg == "--skip-postman-scripts" {
            options.skip_postman_scripts = true;
            continue;
        }
        let value = args.next().ok_or(USAGE)?;
        match arg.as_str() {
            "--origin" => options.origin = value,
            "--env-file" => {
                options.variables = serde_json::from_slice(&read(&value, 1024 * 1024)?)
                    .map_err(|_| "Expected a JSON object with string values")?
            }
            "--junit" => junit = Some(value),
            "--scenario" => options.scenario = Some(read(&value, 5 * 1024 * 1024)?),
            "--checks" => options.rules = Some(read(&value, 1024 * 1024)?),
            "--status" => options.status = value,
            "--content-type" => options.media_type = value,
            "--timeout" => options.timeout_seconds = value.parse().map_err(|_| USAGE)?,
            "--concurrency" => options.concurrency = value.parse().map_err(|_| USAGE)?,
            _ => return Err(USAGE),
        }
    }
    if options.scenario.is_some()
        && [
            "--checks",
            "--content-type",
            "--status",
            "--timeout",
            "--concurrency",
        ]
        .iter()
        .any(|flag| seen.contains(*flag))
    {
        return Err("The scenario supplies checks, timeout, concurrency, status and media type");
    }
    if options.origin.is_empty() {
        return Err(USAGE);
    }
    let bytes = read(&path, 16 * 1024 * 1024)?;
    if let Some(path) = &junit
        && std::path::Path::new(path).try_exists().unwrap_or(true)
    {
        return Err("Choose an unused path for the JUnit report");
    }
    let services =
        Arc::new(AppContainer::in_memory().map_err(|_| "Cannot initialize isolated session")?);
    let result = batch::run(services, &bytes, options).await?;
    if let Some(path) = junit {
        let mut file = std::fs::File::create_new(path)
            .map_err(|_| "Cannot create a new JUnit report. Choose an unused path")?;
        file.write_all(result.junit.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| "Cannot write JUnit report")?;
    }
    println!(
        "{} requests, {} failed, {} skipped",
        result.tests, result.failures, result.skipped
    );
    if result.skipped_scripts > 0 {
        eprintln!(
            "Skipped {} unsupported Postman scripts",
            result.skipped_scripts
        );
    }
    Ok(result.failures == 0)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    if insomnia_ui::workspace_view::run_script_worker() {
        return ExitCode::SUCCESS;
    }
    match run().await {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
