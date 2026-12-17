use insomnia_ui::contracts::{Contract, MAX_BODY, MAX_SPEC};
use std::io::Read;
use std::process::ExitCode;

const USAGE: &str = "rustsomnia-contract SPEC [--compare NEW_SPEC | --check OPERATION STATUS CONTENT_TYPE BODY_FILE]";

fn input(path: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read input")?;
    if bytes.len() > limit {
        return Err("Input exceeds 4 MiB".into());
    }
    Ok(bytes)
}
fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| USAGE))
        .collect::<Result<_, _>>()?;
    let Some((path, rest)) = args.split_first() else {
        return Err(USAGE.into());
    };
    if path == "--help" {
        println!("{USAGE}");
        return Ok(());
    }
    let contract = Contract::parse(&input(path, MAX_SPEC)?)?;
    match rest {
        [] => println!("Checked {} operations", contract.names().count()),
        [mode, path] if mode == "--compare" => {
            let new = Contract::parse(&input(path, MAX_SPEC)?)?;
            for line in contract.compare(&new) {
                println!("{line}");
            }
        }
        [mode, id, status, media, path] if mode == "--check" => {
            contract.response(
                id,
                status.parse().map_err(|_| USAGE)?,
                media,
                &input(path, MAX_BODY)?,
            )?;
            println!("Response matches contract");
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
