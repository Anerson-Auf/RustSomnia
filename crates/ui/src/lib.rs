pub mod bridge;
pub mod contracts;
pub mod theme;
mod transfer;
pub mod workspace_view;
mod yaml;
use gpui::{App, Application, Bounds, Platform, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_component::{Root, ThemeMode};
use insomnia_domain::WorkspaceStartup;
use std::rc::Rc;
use workspace_view::InsomniaAppView;

gpui_kit_assets::icon_assets!(
    RequestIcons,
    [
        Braces,
        Code,
        Download,
        FastForward,
        FolderInput,
        KeyRound,
        Pencil,
        Pin,
        Repeat,
        Save,
        Trash,
    ]
);

struct AppAssets;

impl gpui::AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match RequestIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit_assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        let mut assets = gpui_kit_assets::Assets.list(path)?;
        assets.extend(RequestIcons.list(path)?);
        Ok(assets)
    }
}

pub struct StartupSession(Result<workspace_view::session::Desktop, String>);

impl StartupSession {
    pub fn load(services: &bridge::SharedServices) -> Self {
        Self(workspace_view::session::Desktop::load(services))
    }
    pub fn open_requests(&self) -> Vec<uuid::Uuid> {
        self.0
            .as_ref()
            .ok()
            .and_then(|d| d.workspace.map(|id| d.open_requests(id)))
            .unwrap_or_default()
    }
    pub fn preferred_workspace(&self) -> Option<uuid::Uuid> {
        self.0.as_ref().ok()?.workspace
    }
}

pub fn run_ui_with_platform(
    platform: Rc<dyn Platform>,
    services: bridge::SharedServices,
    initial: WorkspaceStartup,
    session: StartupSession,
) {
    let desktop = session.0;
    Application::with_platform(platform)
        .with_assets(AppAssets)
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            gpui_component::Theme::change(ThemeMode::Dark, None, cx);
            apply_colors(desktop.as_ref().map(|d| d.palette).unwrap_or_default(), cx);
            let bounds = desktop
                .as_ref()
                .ok()
                .and_then(|d| d.bounds(cx))
                .unwrap_or_else(|| Bounds::centered(None, size(px(1360.), px(840.)), cx));
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let opening = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(680.), px(510.))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title("Rustsomnia");
                    let view =
                        cx.new(|cx| InsomniaAppView::new(services, initial, desktop, window, cx));
                    let weak = view.downgrade();
                    window.on_window_should_close(cx, move |w, cx| {
                        weak.update(cx, |view, cx| view.should_close(w, cx))
                            .unwrap_or(true)
                    });
                    cx.new(|cx| Root::new(view, window, cx))
                },
            );
            cx.spawn(async move |cx| {
                let result = opening.await;
                cx.update(|cx| match result {
                    Ok(_) => cx.activate(true),
                    Err(error) => {
                        eprintln!("Cannot open RustSomnia window. {error}");
                        cx.quit();
                    }
                });
            })
            .detach();
        });
}

fn apply_colors(index: u8, cx: &mut App) {
    theme::set_palette(index);
    let t = theme::Theme::default();
    gpui_component::Theme::update(cx, |theme| {
        theme.background = t.bg_input;
        theme.foreground = t.text_primary;
        theme.primary = t.accent;
        theme.primary_foreground = t.bg_app;
        theme.primary_hover = t.accent_hover;
        theme.border = t.border;
        theme.input = t.border;
        theme.ring = t.border_focus;
        theme.muted_foreground = t.text_secondary;
        theme.secondary = t.bg_elevated;
        theme.popover = t.bg_panel;
        theme.accent = t.bg_hover;
    });
}
