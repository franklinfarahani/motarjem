//! The Windows message handler and GPUI render on the same UI thread.
//! Never re-enter GPUI from the window procedure during a theme change.
use crate::studio::{Studio, release_image};
use gpui::*;
use gpui_component::Theme;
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
    pub accent: u32,
    pub focus: u32,
    pub primary: u32,
    pub on_primary: u32,
    pub selected: u32,
    pub on_selected: u32,
    pub contrast: bool,
}

const DARK: Palette = Palette {
    canvas: 0x101021,
    panel: 0x1b1b33,
    edge: 0x393957,
    track: 0x77789e,
    ink: 0xf4f5ff,
    soft: 0xb8bbd6,
    accent: 0xc1bfff,
    focus: 0x5cf0dd,
    primary: 0x4945c4,
    on_primary: 0xffffff,
    selected: 0x35336f,
    on_selected: 0xf4f5ff,
    contrast: false,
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
            accent: ink,
            focus: ink,
            primary: highlight,
            on_primary: text,
            selected: highlight,
            on_selected: text,
            contrast: true,
        }
    }

    pub fn surface(self, dark: u32) -> u32 {
        if self.contrast { self.canvas } else { dark }
    }

    pub fn text(self, dark: u32) -> u32 {
        if self.contrast { self.ink } else { dark }
    }

    pub fn title_bar(self) -> Background {
        if self.contrast {
            solid_background(rgb(self.canvas))
        } else {
            gradient(95., 0x30296e, self.canvas)
        }
    }

    pub fn action(self) -> Background {
        if self.contrast {
            solid_background(rgb(self.primary))
        } else {
            gradient(155., VIOLET, DEEP_VIOLET)
        }
    }

    pub fn rim(self) -> u32 {
        self.text(0x9697ff)
    }

    pub fn active_row(self) -> u32 {
        self.surface(0x2b285e)
    }

    pub fn progress(self) -> Background {
        if self.contrast {
            solid_background(rgb(self.primary))
        } else {
            gradient(90., 0xced2ff, self.focus)
        }
    }

    pub fn hover(self, selected: bool) -> u32 {
        match (selected, self.contrast) {
            (true, true) => self.selected,
            (true, false) => HOVER,
            (false, _) => self.surface(0x3a3a60),
        }
    }

    pub fn pressed(self, selected: bool) -> u32 {
        match (selected, self.contrast) {
            (true, true) => self.selected,
            (true, false) => PRESSED,
            (false, _) => self.surface(0x454571),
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

    fn read() -> Self {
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
            return DARK;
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

    fn apply(self, cx: &mut App) {
        CURRENT.set(self);
        let theme = Theme::global_mut(cx);
        theme.background = rgb(self.canvas).into();
        theme.foreground = rgb(self.ink).into();
        theme.border = rgb(self.edge).into();
        theme.input = rgb(self.track).into();
        theme.ring = rgb(self.focus).into();
        theme.caret = rgb(self.ink).into();
        theme.radius = px(8.);
        theme.secondary = rgb(self.surface(0x303051)).into();
        theme.secondary_foreground = rgb(self.ink).into();
        theme.secondary_hover = rgb(self.hover(false)).into();
        theme.secondary_active = rgb(self.pressed(false)).into();
        theme.muted_foreground = rgb(self.soft).into();
        theme.scrollbar_thumb = rgb(self.track).into();
        theme.scrollbar_thumb_hover = rgb(self.soft).into();
        theme.primary = rgb(self.primary).into();
        theme.primary_foreground = rgb(self.on_primary).into();
        theme.primary_hover = rgb(self.hover(true)).into();
        theme.primary_active = rgb(self.pressed(true)).into();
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

pub(in crate::studio) fn init(cx: &mut App) {
    Palette::read().apply(cx);
}

pub(in crate::studio) fn watch(cx: &mut Context<Studio>) {
    let (sender, receiver) = async_channel::bounded(1);
    CHANGES.set(Some(sender));
    cx.spawn(async move |this, cx| {
        while receiver.recv().await.is_ok() {
            let next = Palette::read();
            if next == colors() {
                continue;
            }
            if this
                .update(cx, |s, cx| {
                    next.apply(cx);
                    for (_, (image, _, _)) in s.labels.borrow_mut().drain() {
                        release_image(image, cx);
                    }
                    s.refresh_lines(cx);
                    if let Some(draft) = &s.draft {
                        draft.update(cx, |input, cx| input.recolor(cx));
                    }
                    cx.refresh_windows();
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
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

    #[::core::prelude::v1::test]
    fn action_and_selection_labels_contrast_with_each_fill() {
        for background in [
            VIOLET,
            DEEP_VIOLET,
            DARK.primary,
            DARK.selected,
            HOVER,
            PRESSED,
        ] {
            for foreground in [DARK.on_primary, DARK.on_selected] {
                let ratio = (luminance(foreground) + 0.05) / (luminance(background) + 0.05);
                assert!(
                    ratio >= 4.5,
                    "{foreground:06x} on {background:06x}: {ratio}"
                );
            }
        }
    }

    #[::core::prelude::v1::test]
    fn contrast_themes_keep_system_fills_and_selection() {
        let p = Palette::system(0xffffff, 0, 0x000080, 0xffffff);
        assert_eq!(p.title_bar(), solid_background(rgb(p.canvas)));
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
            Palette::system(0xffffff, 0, 0x000080, 0xffffff),
            Palette::system(0, 0xffffff, 0xffff00, 0),
        ] {
            for surface in [p.canvas, p.panel] {
                for foreground in [p.track, p.focus] {
                    let a = luminance(surface);
                    let b = luminance(foreground);
                    assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.);
                }
            }
            assert_ne!(p.primary, p.on_primary);
            assert_ne!(p.selected, p.on_selected);
        }
    }
}
