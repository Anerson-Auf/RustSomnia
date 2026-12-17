#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::sync::Arc;

use gpui_platform::current_platform;
use insomnia_app::bootstrap::{AppContainer, default_database_path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if insomnia_ui::workspace_view::run_script_worker() {
        return Ok(());
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--version") {
        println!("Rustsomnia {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    #[cfg(windows)]
    {
        if std::env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--apply-update")
        {
            return insomnia_app::run_update_helper().map_err(Into::into);
        }
        use windows_sys::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        };
        let name: Vec<u16> = "Local\\Rustsomnia.Desktop.70617179\0"
            .encode_utf16()
            .collect();
        // The OS owns the handle until process exit, including while SQLite shuts down.
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if mutex.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
    }
    let db_path = default_database_path();
    let container = Arc::new(AppContainer::new(&db_path)?);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let services: insomnia_ui::bridge::SharedServices = container.clone();
    let session = insomnia_ui::StartupSession::load(&services);
    let initial =
        rt.block_on(container.resume(session.preferred_workspace(), session.open_requests()))?;

    let _guard = rt.enter();
    let platform = current_platform(false);
    insomnia_ui::run_ui_with_platform(platform, services, initial, session);
    Ok(())
}
