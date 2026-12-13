//! Windows startup, native controls and system appearance.

pub(super) mod accessibility;
pub(super) mod dialogs;
pub(super) mod palette;
pub(super) mod titlebar;

use super::{Studio, view};
use gpui::*;
use gpui_component::{Root, Theme, ThemeMode, scroll::ScrollbarShow};

pub(super) fn init_ui(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../../assets/Inter.ttf"
        ))])
        .expect("embedded Inter font");
    gpui_component::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    let theme = Theme::global_mut(cx);
    theme.font_family = "Inter".into();
    theme.scrollbar_show = ScrollbarShow::Always;
    palette::init(cx);
}

pub(crate) fn run() {
    Application::new().with_assets(view::Assets).run(|cx| {
        init_ui(cx);
        let bounds = titlebar::initial_bounds(cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Motarjem".into()),
                    ..gpui_component::TitleBar::title_bar_options()
                }),
                show: false,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(titlebar::minimum_size()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Studio::new(window, cx));
                window.activate_window();
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
}
