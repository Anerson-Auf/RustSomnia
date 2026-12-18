use insomnia_app::bootstrap::AppContainer;
use insomnia_ui::workspace_view::batch;
use std::{
    io::{Read, Write},
    process::ExitCode,
    sync::Arc,
};

#[cfg(feature = "kafka")]
#[path = "rustsomnia-run/kafka.rs"]
mod kafka;
#[path = "rustsomnia-run/live_html.rs"]
mod live_html;

#[path = "rustsomnia-run/cloud.rs"]
mod cloud;
#[path = "rustsomnia-run/views.rs"]
mod views;
const USAGE: &str = "rustsomnia-run --postman-sync MANIFEST.json MIRROR.json [--apply] [--allow-writes] [--allow-deletions] [--resolve [RESOURCE=]local|remote] [--watch SECONDS]\nrustsomnia-run --postman-local MIRROR.json --origin URL [OPTIONS]\nrustsomnia-run --postman-list RESOURCE [--region us|eu] [--workspace ID] [--cursor VALUE | --offset N]\nrustsomnia-run --postman-cloud MANIFEST.json --origin URL [OPTIONS]\nrustsomnia-run --install-postman-sandbox\nrustsomnia-run COLLECTION.json --origin URL [--env-file FILE] [--postman-globals FILE] [--vault-env NAME=VARIABLE] [--postman-packages FILE] [--postman-datasets FILE] [--postman-cli PATH --postman-view ALIAS=DATASET_ID/VIEW] [--checks FILE | --scenario FILE] [--junit FILE] [--visualizer FILE] [--status 2xx] [--content-type MIME] [--timeout SECONDS] [--concurrency N] [--allow-writes] [--allow-actions] [--allow-scripts | --skip-postman-scripts]";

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
fn write_html(file: &mut impl Write, previews: &[(usize, String)]) -> std::io::Result<()> {
    writeln!(
        file,
        r#"<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'; style-src 'unsafe-inline'"><title>RustSomnia</title>
<style>body{{font:16px/1.5 system-ui,sans-serif;max-width:68rem;margin:2rem auto;padding:0 1rem;overflow-wrap:anywhere;color-scheme:light dark}}table{{border-collapse:collapse}}td,th{{border:1px solid #8888;padding:.35rem .7rem;text-align:left}}pre{{white-space:pre-wrap}}section{{margin-bottom:3rem}}</style>"#
    )?;
    for (number, html) in previews {
        writeln!(file, "<section><h2>Request {number}</h2>{html}</section>")?;
    }
    Ok(())
}

async fn install() -> Result<bool, &'static str> {
    let error = "Cannot download the Postman sandbox from npm";
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|_| error)?;
    for bundle in batch::POSTMAN_BUNDLES {
        let mut response = client.get(bundle.url).send().await.map_err(|_| error)?;
        if !response.status().is_success() {
            return Err(error);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| error)? {
            if chunk.len() > batch::MAX_ARCHIVE - bytes.len() {
                return Err(error);
            }
            bytes.extend_from_slice(&chunk);
        }
        bundle.install(&bytes)?;
    }
    println!("Postman sandbox installed for this user");
    Ok(true)
}

async fn run() -> Result<bool, &'static str> {
    let mut args = std::env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    let path = args.next().ok_or(USAGE)?;
    if path == "--postman-sync" {
        return cloud::synchronize(args).await;
    }
    if path == "--postman-list" {
        return cloud::list(args).await;
    }
    if path == "--install-postman-sandbox" && args.len() == 0 {
        return install().await;
    }
    #[cfg(feature = "kafka")]
    if path == "--kafka" {
        return kafka::run(args).await;
    }
    if path == "--help" || path == "-h" {
        #[cfg(feature = "kafka")]
        println!("{}", kafka::USAGE);
        println!("{USAGE}");
        #[cfg(windows)]
        println!(
            "Use --web-preview N [--web-assets FILE] with --allow-scripts to open result N in WebView2"
        );
        println!("Add --live-html with --allow-scripts to serve an interactive report on loopback");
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
        globals: Default::default(),
        vault: Default::default(),
        packages: Default::default(),
        datasets: Default::default(),
        rules: None,
        scenario: None,
    };
    let manifest = if matches!(path.as_str(), "--postman-cloud" | "--postman-local") {
        Some(args.next().ok_or(USAGE)?)
    } else {
        None
    };
    let mut junit = None;
    let mut visualizer = None;
    let mut live = false;
    let mut web: Option<usize> = None;
    let mut assets: Option<std::path::PathBuf> = None;
    let mut seen = std::collections::HashSet::new();
    let mut cli = None;
    let mut views = Vec::new();
    while let Some(arg) = args.next() {
        if arg == "--postman-view" {
            views.push(views::View::parse(&args.next().ok_or(USAGE)?)?);
            continue;
        }
        if arg == "--vault-env" {
            let binding = args.next().ok_or(USAGE)?;
            let (name, value) = cloud::vault(&binding)?;
            if options.vault.insert(name, value).is_some() {
                return Err("Duplicate vault binding");
            }
            continue;
        }
        if !seen.insert(arg.clone()) {
            return Err(USAGE);
        }
        if arg == "--live-html" {
            live = true;
            continue;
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
            "--web-assets" => assets = Some(value.into()),
            "--web-preview" => {
                web = Some(
                    value
                        .parse()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("Expected a positive result number")?,
                )
            }
            "--origin" => options.origin = value,
            "--postman-cli" => cli = Some(std::path::PathBuf::from(value)),
            "--postman-globals" if manifest.is_none() => {
                let value = serde_json::from_slice(&read(&value, 1024 * 1024)?)
                    .map_err(|_| "Expected exported Postman globals")?;
                options.globals = cloud::variables(&value)?;
            }
            "--env-file" => {
                options.variables = serde_json::from_slice(&read(&value, 1024 * 1024)?)
                    .map_err(|_| "Expected a JSON object with string values")?
            }
            "--postman-datasets" => {
                options.datasets = serde_json::from_slice(&read(&value, 1024 * 1024)?).map_err(
                    |_| "Expected named Postman datasets with tables and optional views",
                )?;
            }
            "--postman-packages" => {
                options.packages = serde_json::from_slice(&read(&value, 1024 * 1024)?)
                    .map_err(|_| "Expected package names mapped to JavaScript source strings")?;
            }
            "--junit" => junit = Some(value),
            "--visualizer" => visualizer = Some(value),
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
    if assets.is_some() && web.is_none() {
        return Err("--web-assets requires --web-preview");
    }
    if web.is_some()
        && (!cfg!(windows) || !options.allow_scripts || options.skip_postman_scripts || live)
    {
        return Err(
            "Web preview needs Windows and --allow-scripts and cannot be combined with --live-html",
        );
    }
    if live && (!options.allow_scripts || options.skip_postman_scripts) {
        return Err("Use --live-html with --allow-scripts");
    }
    if options.origin.is_empty() {
        return Err(USAGE);
    }
    options.validate_settings()?;
    if let Some(path) = &visualizer
        && (Some(path) == junit.as_ref() || std::path::Path::new(path).try_exists().unwrap_or(true))
    {
        return Err("Choose an unused path for the HTML preview");
    }
    if let Some(path) = &junit
        && std::path::Path::new(path).try_exists().unwrap_or(true)
    {
        return Err("Choose an unused path for the JUnit report");
    }
    if !views.is_empty() || cli.is_some() {
        if !options.allow_scripts || !(1..=4).contains(&views.len()) || options.skip_postman_scripts
        {
            return Err("Supply up to four saved views and --allow-scripts");
        }
        let program = cli
            .as_deref()
            .ok_or("Specify an absolute Postman CLI path with --postman-cli")?;
        views::View::validate(&views, program, &options.datasets)?;
        batch::verify_postman()?;
    }
    let bytes = if let Some(file) = manifest {
        let source = if path == "--postman-local" {
            cloud::local(std::path::Path::new(&file), options.allow_scripts)?
        } else {
            let config = cloud::Config::parse(&read(&file, 64 * 1024)?)?;
            config.download(options.allow_scripts).await?
        };
        options.globals = source.globals;
        for (k, v) in source.environment {
            options.variables.entry(k).or_insert(v);
        }
        for (k, v) in source.packages {
            if options.packages.insert(k, v).is_some() {
                return Err("Duplicate Postman package");
            }
        }
        source.collection
    } else {
        read(&path, 16 * 1024 * 1024)?
    };
    if let Some(program) = cli {
        for view in views {
            let dataset = options.datasets.entry(view.alias.clone()).or_default();
            view.load(&program, dataset).await?;
        }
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
    if let Some(path) = visualizer {
        if result.visualizations.is_empty() {
            return Err("No HTML previews. Check pm.visualizer.set and --install-postman-sandbox");
        }
        let mut file = std::fs::File::create_new(path).map_err(|_| "Cannot create HTML preview")?;
        write_html(&mut file, &result.visualizations)
            .and_then(|_| file.sync_all())
            .map_err(|_| "Cannot write HTML preview")?;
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
    #[cfg(windows)]
    if let Some(number) = web {
        let input = result
            .interactive
            .get(&number)
            .ok_or("No web preview for this result")?;
        batch::open_web_preview(input, assets.as_deref()).await?;
    }
    let success = result.failures == 0;
    if live {
        live_html::serve(result).await?;
    }
    Ok(success)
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
