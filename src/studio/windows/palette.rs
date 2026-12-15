//! The Windows message handler and GPUI render on the same UI thread.
//! Never re-enter GPUI from the window procedure during a theme change.
use crate::studio::{Studio, release_image};
use gpui::*;
use gpui_component::{Theme, ThemeMode, scroll::ScrollbarShow};
use motarjem::library::Settings;
use std::cell::Cell;
use std::cell::RefCell;
use windows_sys::Win32::{
    Graphics::Gdi::{
        COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor,
    },
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SPI_GETHIGHCONTRAST, SystemParametersInfoW},
    },
};

#[derive(Clone, Copy, PartialEq)]
pub(in crate::studio) struct Palette {
    pub canvas: u32,
    pub panel: u32,
    pub edge: u32,
    pub track: u32,
    pub ink: u32,
    pub soft: u32,
    pub axis_label: u32,
    pub accent: u32,
    pub focus: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub selected: u32,
    pub on_selected: u32,
    pub secondary: u32,
    pub hover: u32,
    pub pressed: u32,
    pub rim: u32,
    pub warning: u32,
    pub error: u32,
    pub disabled: u32,
    pub contrast: bool,
}

const DARK: Palette = Palette {
    canvas: 0x141415,
    panel: 0x202021,
    edge: 0x39393b,
    track: 0x77777c,
    ink: 0xf6f6f7,
    soft: 0xbababf,
    axis_label: 0xd0d0d4,
    accent: 0xbab6ff,
    focus: 0x60dfcd,
    primary: 0x4945c4,
    on_primary: 0xffffff,
    selected: 0x343437,
    on_selected: 0xf6f6f7,
    secondary: 0x303032,
    hover: 0x3c3c3f,
    pressed: 0x47474b,
    rim: 0x9994ff,
    warning: 0xffd28a,
    error: 0xffb4a8,
    disabled: 0x99999f,
    contrast: false,
};

const LIGHT: Palette = Palette {
    canvas: 0xf3f3f4,
    panel: 0xffffff,
    edge: 0xdadadc,
    track: 0x85858a,
    ink: 0x1c1c1e,
    soft: 0x545459,
    axis_label: 0x606065,
    accent: 0x4941b5,
    focus: 0x006e64,
    selected: 0xf0efff,
    on_selected: 0x39319a,
    secondary: 0xe7e7e9,
    hover: 0xdedee1,
    pressed: 0xd1d1d5,
    rim: 0x6359ce,
    warning: 0x884900,
    error: 0xb02524,
    disabled: 0x707075,
    ..DARK
};

const VIOLET: u32 = 0x5855d7;
const DEEP_VIOLET: u32 = 0x352d9b;
const HOVER: u32 = 0x605dd9;
const PRESSED: u32 = 0x342d8c;

fn gradient(angle: f32, start: u32, end: u32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(start), 0.),
        linear_color_stop(rgb(end), 1.),
    )
}

impl Palette {
    fn system(canvas: u32, ink: u32, highlight: u32, text: u32) -> Self {
        Self {
            canvas,
            panel: canvas,
            edge: ink,
            track: ink,
            ink,
            soft: ink,
            axis_label: ink,
            accent: ink,
            focus: ink,
            primary: highlight,
            on_primary: text,
            selected: highlight,
            on_selected: text,
            secondary: canvas,
            hover: canvas,
            pressed: canvas,
            rim: ink,
            warning: ink,
            error: ink,
            disabled: ink,
            contrast: true,
        }
    }

    pub fn action(self) -> Background {
        if self.contrast {
            solid_background(rgb(self.primary))
        } else {
            gradient(155., VIOLET, DEEP_VIOLET)
        }
    }

    pub fn active_row(self) -> u32 {
        if self.contrast {
            self.canvas
        } else {
            self.secondary
        }
    }

    pub fn progress(self) -> Background {
        if self.contrast {
            solid_background(rgb(self.primary))
        } else {
            gradient(90., self.accent, self.focus)
        }
    }

    pub fn hover(self, selected: bool) -> u32 {
        if selected && self.contrast {
            self.selected
        } else {
            self.hover
        }
    }

    pub fn pressed(self, selected: bool) -> u32 {
        if selected && self.contrast {
            self.selected
        } else {
            self.pressed
        }
    }

    // Contrast themes can map both cue borders to the same system ink.
    pub fn cue_border(self, active: bool) -> (u32, f32) {
        match (active, self.contrast) {
            (true, true) => (self.ink, 3.),
            (true, false) => (self.focus, 1.),
            (false, _) => (self.edge, 1.),
        }
    }

    fn read(light_mode: bool) -> Self {
        let size = std::mem::size_of::<HIGHCONTRASTW>() as u32;
        let mut settings = HIGHCONTRASTW {
            cbSize: size,
            dwFlags: 0,
            lpszDefaultScheme: std::ptr::null_mut(),
        };
        // SPI_GETHIGHCONTRAST writes a HIGHCONTRASTW of exactly cbSize bytes.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&raw mut settings).cast(), 0)
        };
        if ok == 0 || settings.dwFlags & HCF_HIGHCONTRASTON == 0 {
            return if light_mode { LIGHT } else { DARK };
        }
        // COLORREF is 0x00BBGGRR. GPUI takes 0x00RRGGBB.
        let get = |role| unsafe { GetSysColor(role) }.swap_bytes() >> 8;
        Self::system(
            get(COLOR_WINDOW),
            get(COLOR_WINDOWTEXT),
            get(COLOR_HIGHLIGHT),
            get(COLOR_HIGHLIGHTTEXT),
        )
    }

    fn apply(self, prefs: &Settings, cx: &mut App) {
        CURRENT.set(self);
        let mode = if prefs.light_mode {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        Theme::change(mode, None, cx);
        let theme = Theme::global_mut(cx);
        theme.font_family = "Inter".into();
        theme.font_size = px(18. * prefs.zoom as f32 / 100.);
        theme.scrollbar_show = ScrollbarShow::Always;
        theme.background = rgb(self.canvas).into();
        theme.foreground = rgb(self.ink).into();
        theme.border = rgb(self.edge).into();
        theme.input = rgb(self.track).into();
        theme.ring = rgb(self.focus).into();
        theme.caret = rgb(self.ink).into();
        theme.radius = px(8.);
        theme.secondary = rgb(self.secondary).into();
        theme.secondary_foreground = rgb(self.ink).into();
        theme.secondary_hover = rgb(self.hover(false)).into();
        theme.secondary_active = rgb(self.pressed(false)).into();
        theme.muted_foreground = rgb(self.soft).into();
        theme.scrollbar_thumb = rgb(self.track).into();
        theme.scrollbar_thumb_hover = rgb(self.soft).into();
        theme.primary = rgb(self.primary).into();
        theme.primary_foreground = rgb(self.on_primary).into();
        theme.primary_hover = rgb(if self.contrast { self.primary } else { HOVER }).into();
        theme.primary_active = rgb(if self.contrast { self.primary } else { PRESSED }).into();
        theme.title_bar = theme.background;
        theme.title_bar_border = theme.border;
        theme.popover = rgb(self.panel).into();
        theme.popover_foreground = theme.foreground;
    }
}

thread_local! {
    static CURRENT: Cell<Palette> = const { Cell::new(DARK) };
    static CHANGES: RefCell<Option<async_channel::Sender<()>>> = const { RefCell::new(None) };
}

pub(in crate::studio) fn colors() -> Palette {
    CURRENT.get()
}

pub(in crate::studio) fn changed() {
    CHANGES.with_borrow(|sender| {
        if let Some(sender) = sender {
            let _ = sender.try_send(());
        }
    });
}

pub(in crate::studio) fn init(prefs: &Settings, cx: &mut Context<Studio>) {
    Palette::read(prefs.light_mode).apply(prefs, cx);
    let (sender, receiver) = async_channel::bounded(1);
    CHANGES.set(Some(sender));
    cx.spawn(async move |this, cx| {
        while receiver.recv().await.is_ok() {
            if this.update(cx, Studio::refresh_theme).is_err() {
                break;
            }
        }
    })
    .detach();
}

impl Studio {
    pub(in crate::studio) fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.prefs.light_mode = !self.prefs.light_mode;
        self.refresh_theme(cx);
        self.persist();
        cx.notify();
    }

    fn refresh_theme(&mut self, cx: &mut Context<Self>) {
        let next = Palette::read(self.prefs.light_mode);
        if next == colors() {
            return;
        }
        next.apply(&self.prefs, cx);
        // Persian labels, font samples and transcript lines cache their ink in the pixels.
        for (_, (image, _, _)) in self.labels.borrow_mut().drain() {
            release_image(image, cx);
        }
        self.clear_line_images(cx);
        self.search.update(cx, |input, cx| input.recolor(cx));
        if let Some(draft) = &self.draft {
            draft.update(cx, |input, cx| input.recolor(cx));
        }
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        let linear = |shift: u32| {
            let c = ((rgb >> shift) & 255) as f64 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
    }

    fn check_contrast(foreground: u32, background: u32, minimum: f64) {
        let a = luminance(foreground);
        let b = luminance(background);
        let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(
            ratio >= minimum,
            "{foreground:06x} on {background:06x}: {ratio}"
        );
    }

    #[::core::prelude::v1::test]
    fn labels_contrast_with_their_fills_in_both_modes() {
        for p in [DARK, LIGHT] {
            for fill in [VIOLET, DEEP_VIOLET, p.primary, HOVER, PRESSED] {
                check_contrast(p.on_primary, fill, 4.5);
            }
            for fill in [p.selected, p.hover(true), p.pressed(true)] {
                check_contrast(p.on_selected, fill, 4.5);
            }
            for fill in [p.canvas, p.panel, p.secondary] {
                for ink in [p.ink, p.soft, p.warning, p.error, p.focus, p.accent] {
                    check_contrast(ink, fill, 4.5);
                }
            }
        }
    }

    #[::core::prelude::v1::test]
    fn contrast_themes_keep_system_fills_and_selection() {
        let p = Palette::system(0xffffff, 0, 0x000080, 0xffffff);
        assert_eq!(p.action(), solid_background(rgb(p.primary)));
        assert_eq!(p.progress(), solid_background(rgb(p.primary)));
        assert_eq!(p.hover(true), p.selected);
        assert_eq!(p.pressed(false), p.canvas);
    }

    #[::core::prelude::v1::test]
    fn active_cue_stays_distinct_even_with_monochrome_system_colors() {
        for (paper, ink) in [(0xffffff, 0), (0, 0xffffff)] {
            let p = Palette::system(paper, ink, ink, paper);
            let (color, weight) = p.cue_border(true);
            assert_eq!(color, ink);
            assert!(weight > p.cue_border(false).1);
        }
        assert_ne!(DARK.cue_border(true), DARK.cue_border(false));
    }

    #[::core::prelude::v1::test]
    fn essential_edges_stand_out_on_both_surfaces() {
        for p in [
            DARK,
            LIGHT,
            Palette::system(0xffffff, 0, 0x000080, 0xffffff),
            Palette::system(0, 0xffffff, 0xffff00, 0),
        ] {
            for surface in [p.canvas, p.panel] {
                for foreground in [p.track, p.focus] {
                    check_contrast(foreground, surface, 3.);
                }
            }
            assert_ne!(p.primary, p.on_primary);
            assert_ne!(p.selected, p.on_selected);
        }
    }
}
