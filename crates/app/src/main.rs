use std::sync::Arc;

use gpui_platform::current_platform;
use insomnia_app::bootstrap::{AppContainer, default_database_path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let db_path = default_database_path();
    let container = Arc::new(AppContainer::new(&db_path)?);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let initial_workspaces = rt.block_on(container.ensure_default_workspace())?;

    let _guard = rt.enter();
    let platform = current_platform(false);
    insomnia_ui::run_ui_with_platform(platform, container, initial_workspaces);
    Ok(())
}
