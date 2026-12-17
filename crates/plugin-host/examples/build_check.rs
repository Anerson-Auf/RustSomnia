//! Compile a local WebAssembly text file for Request Runner.
use std::{fs::OpenOptions, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = PathBuf::from(std::env::args_os().nth(1).ok_or("Pass a .wat file")?);
    let bytes = wat::parse_file(&source)?;
    insomnia_plugin_host::WasmCheck::compile(&bytes)?;
    let dest = source.with_extension("wasm");
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&dest)?
        .write_all(&bytes)?;
    println!("{}", dest.display());
    Ok(())
}
