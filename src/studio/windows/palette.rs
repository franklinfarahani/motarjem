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
    canvas: 0x101622,
    panel: 0x192131,
    edge: 0x303c52,
    track: 0x697c9b,
    ink: 0xf2f5fd,
    soft: 0xa8b6cd,
    accent: 0xc2b3ff,
    focus: 0x84e2ce,
    primary: 0xc2b3ff,
    on_primary: 0x101622,
    selected: 0x383656,
    on_selected: 0xc2b3ff,
    contrast: false,
};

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

    // Contrast themes can map both cue borders to the same system ink.
    pub fn cue_border(self, active: bool) -> (u32, f32) {
        match (active, self.contrast) {
            (true, true) => (self.ink, 3.),
            (true, false) => (0x9483e2, 1.),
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
        theme.secondary = rgb(self.surface(0x28344a)).into();
        theme.secondary_foreground = rgb(self.ink).into();
        theme.secondary_hover = rgb(self.surface(0x37435b)).into();
        theme.secondary_active = rgb(self.surface(0x414d67)).into();
        theme.muted_foreground = rgb(self.soft).into();
        theme.scrollbar_thumb = rgb(self.track).into();
        theme.scrollbar_thumb_hover = rgb(self.soft).into();
        theme.primary = rgb(self.primary).into();
        theme.primary_foreground = rgb(self.on_primary).into();
        theme.primary_hover = rgb(if self.contrast {
            self.primary
        } else {
            0xd2c8ff
        })
        .into();
        theme.primary_active = rgb(if self.contrast {
            self.primary
        } else {
            0xaf99fb
        })
        .into();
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
