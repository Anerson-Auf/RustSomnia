pub mod bridge;
mod text_field;
pub mod theme;
pub mod workspace_view;

use std::rc::Rc;

use bridge::SharedServices;
use gpui::{
    App, Application, Bounds, Platform, WindowBounds, WindowOptions, prelude::*, px, size,
};
use insomnia_domain::Workspace;
use text_field::register_text_field_bindings;
use workspace_view::InsomniaAppView;

pub fn run_ui_with_platform(
    platform: Rc<dyn Platform>,
    services: SharedServices,
    initial_workspaces: Vec<Workspace>,
) {
    Application::with_platform(platform).run(move |cx: &mut App| {
        register_text_field_bindings(cx);

        let bounds = Bounds::centered(None, size(px(1360.0), px(840.0)), cx);
        let services = services.clone();
        let workspaces = initial_workspaces.clone();

        let task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |_, cx| cx.new(|cx| InsomniaAppView::new(services, workspaces, cx)),
        );

        cx.spawn(async move |_cx| {
            if let Err(err) = task.await {
                eprintln!("open_window failed: {err:?}");
            }
        })
        .detach();

        cx.activate(true);
    });
}
