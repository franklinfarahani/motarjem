//! Shared controls, window layout and keyboard routing.

mod assets;
pub(super) mod persian;
mod preview;
mod setup;
mod transcript;

pub(super) use assets::Assets;

use super::{
    Studio, Tab, release_image,
    windows::{accessibility, dialogs, palette::colors, titlebar},
};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{
    IconName, Sizable, Theme, button::*, h_flex, scroll::ScrollableElement, v_flex,
};
use motarjem::{library::amount, media};
use rfd::MessageDialog;
use std::sync::{Arc, atomic::Ordering};

const WINDOW_INSET: f32 = 16.;

pub(super) struct CachedLine {
    image: Arc<RenderImage>,
    height: f32,
    used: bool,
}

impl Studio {
    // Lay out the panes together once the header and wrapping footer have taken their space.
    fn workspace(&self, needs_tools: bool, cx: &Context<Self>) -> Div {
        let studio = cx.entity();
        div().flex_1().min_h_0().child(
            canvas(
                move |bounds, window, cx| {
                    let mut row = studio.update(cx, |s, cx| {
                        s.panes(bounds.size, window, needs_tools, cx)
                            .into_any_element()
                    });
                    row.prepaint_as_root(
                        bounds.origin,
                        bounds.size.map(AvailableSpace::Definite),
                        window,
                        cx,
                    );
                    row
                },
                |_, mut row, window, cx| row.paint(window, cx),
            )
            .size_full(),
        )
    }

    fn panes(
        &mut self,
        size: Size<Pixels>,
        window: &Window,
        needs_tools: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let width = f32::from(size.width);
        let captions = !self.cues.is_empty();
        let inspector = if captions {
            (width * 0.22).clamp(252., 304.)
        } else {
            0.
        };
        let available = width - inspector;
        let (preview, preview_width) = self.screen(
            window,
            needs_tools,
            available * 0.44,
            size.height.into(),
            cx,
        );
        let center = available - preview_width;
        // Bucket the wrap width to avoid rerasterizing every cue on every resize pixel.
        let text = (center - 76.) as u32;
        let wrap = (text / 48 * 48).clamp(48, 720);
        if wrap != self.line_width {
            self.line_width = wrap;
            self.refresh_lines(cx);
            if let Some(i) = self.timeline.selected() {
                self.reveal_cue(i);
            }
        }
        div()
            .flex()
            .flex_row()
            .size_full()
            .child(preview)
            .child(if let Some(input) = &self.draft {
                self.editing(input.clone(), cx)
            } else {
                self.controls(window, needs_tools, center, cx)
            })
            .when(captions, |v| v.child(self.inspector(inspector, cx)))
    }
}

fn contains_arabic(text: &str) -> bool {
    text.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c))
}

// GPUI tabs through clipped buttons too. Bring their row into view on entry,
// then leave manual scrolling alone until focus moves to another row.
#[derive(IntoElement)]
pub(super) struct ScrollRow {
    pub index: usize,
    pub scroll: ScrollHandle,
    pub row: Stateful<Div>,
}

impl RenderOnce for ScrollRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { index, scroll, row } = self;
        let state = window.use_keyed_state(("row-focus", index), cx, |_, cx| {
            (
                cx.focus_handle().tab_stop(false),
                std::cell::Cell::new(false),
            )
        });
        let (handle, was_focused) = state.read(cx);
        let focused = handle.contains_focused(window, cx);
        if !was_focused.replace(focused) && focused {
            if scroll
                .bounds_for_item(index)
                .is_some_and(|b| b.size.height > scroll.bounds().size.height)
            {
                scroll.scroll_to_top_of_item(index);
            } else {
                scroll.scroll_to_item(index);
            }
        }
        row.track_focus(handle)
    }
}

pub(super) fn scroll_area(list: Stateful<Div>, scroll: &ScrollHandle) -> Div {
    v_flex()
        .relative()
        .flex_1()
        .min_h_0()
        .child(list)
        .vertical_scrollbar(scroll)
}

impl Studio {
    pub(super) fn scale(&self) -> f32 {
        self.prefs.zoom as f32 / 100. * 1.125
    }

    pub(super) fn number(&self, text: &str) -> String {
        if self.prefs.fa {
            media::persian_digits(text)
        } else {
            text.into()
        }
    }

    pub(super) fn zoom(&mut self, step: i16, window: &mut Window, cx: &mut Context<Self>) {
        let zoom = if step == 0 {
            100
        } else {
            (self.prefs.zoom as i16 + step).clamp(80, 150) as u16
        };
        if self.prefs.zoom == zoom {
            return;
        }
        self.cancel_drag(cx);
        self.prefs.zoom = zoom;
        let rem = px(16. * self.scale());
        Theme::global_mut(cx).font_size = rem;
        window.set_rem_size(rem);
        for (_, (image, _, _)) in self.labels.borrow_mut().drain() {
            release_image(image, cx);
        }
        self.refresh_lines(cx);
        if let Some(i) = self.timeline.selected() {
            self.reveal_cue(i);
        }
        self.persist();
        window.refresh();
        cx.notify();
    }

    fn zoom_controls(&self, cx: &Context<Self>) -> Div {
        let level = self.prefs.zoom;
        h_flex()
            .flex_none()
            .gap(px(2.))
            .rounded_lg()
            .bg(rgb(colors().panel))
            .border_1()
            .border_color(rgb(colors().edge))
            .child(
                self.control("zoom-out")
                    .ghost()
                    .small()
                    .icon(IconName::Minus)
                    .disabled(level <= 80)
                    .tooltip(self.tr("Zoom out", "کوچک‌نمایی"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(-10, w, cx))),
            )
            .child(
                self.control("zoom-reset")
                    .ghost()
                    .small()
                    .label(self.number(&format!("{level}%")))
                    .tooltip(self.tr("Reset zoom", "اندازهٔ پیش‌فرض"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(0, w, cx))),
            )
            .child(
                self.control("zoom-in")
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .disabled(level >= 150)
                    .tooltip(self.tr("Zoom in", "بزرگ‌نمایی"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(10, w, cx))),
            )
    }

    // GPUI 0.2.2 on Windows doesn't lay out RTL glyphs correctly. Cache the shaped labels.
    pub fn text(&self, text: &str, size: f32, color: u32, max: f32) -> AnyElement {
        let size = (size * self.scale()).round();
        // Keep Latin units after their localized amounts, even in the RTL interface.
        let rtl = contains_arabic(text);
        let localized;
        let text = if self.prefs.fa && text.contains(|c: char| c.is_ascii_digit()) {
            // Preserve the file format name in mixed Farsi and Latin labels.
            localized = media::persian_digits(text).replace("MP۴", "MP4");
            &localized
        } else {
            text
        };
        if rtl {
            let key = (text.to_string(), size as u32, color, max as u32);
            let mut labels = self.labels.borrow_mut();
            let (data, w, h) = labels
                .entry(key)
                .or_insert_with(|| self.typesetter.borrow_mut().label(text, size, color, max));
            img(data.clone())
                .w(px(*w))
                .h(px(*h))
                .max_w_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        } else {
            div()
                .max_w(px(max))
                .text_size(px(size))
                .text_color(rgb(color))
                .child(text.to_string())
                .into_any_element()
        }
    }
    pub(super) fn control(&self, id: impl Into<ElementId>) -> accessibility::Control {
        accessibility::Control::new(&self.access, id).focus(|s| s.border_color(rgb(colors().focus)))
    }

    // Shaped Persian labels are images and cannot inherit the button foreground.
    fn labeled(
        &self,
        id: impl Into<ElementId>,
        text: &str,
        ink: u32,
        disabled: bool,
    ) -> accessibility::Control {
        let color = if disabled { colors().disabled } else { ink };
        let button = self
            .control(id)
            .named(text)
            .disabled(disabled)
            .text_color(rgb(color))
            .when(self.prefs.zoom >= 120, |b| b.compact());
        if contains_arabic(text) {
            // Leave room for the full download size on Farsi buttons at 150% zoom.
            button.child(self.text(text, 14., color, 420.))
        } else {
            button.label(text.to_owned())
        }
    }

    pub(super) fn button(
        &self,
        id: impl Into<ElementId>,
        text: &str,
        primary: bool,
        disabled: bool,
    ) -> accessibility::Control {
        self.labeled(
            id,
            text,
            if primary {
                colors().on_primary
            } else {
                colors().ink
            },
            disabled,
        )
        .when(primary, |b| {
            b.primary()
                .font_weight(FontWeight::SEMIBOLD)
                .when(!disabled, |b| {
                    b.bg(colors().action()).border_color(rgb(colors().rim))
                })
        })
    }

    pub(super) fn pill(
        &self,
        id: &'static str,
        label: &str,
        on: bool,
        disabled: bool,
        cx: &App,
    ) -> accessibility::Control {
        let palette = colors();
        let (ink, background, border) = if on {
            (palette.on_selected, palette.selected, palette.rim)
        } else {
            (palette.soft, palette.canvas, palette.track)
        };
        self.labeled(id, label, ink, disabled).checked(on).custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(background).into())
                .foreground(rgb(ink).into())
                .border(rgb(border).into())
                .hover(rgb(palette.hover(on)).into())
                .active(rgb(palette.pressed(on)).into()),
        )
    }

    fn back_icon(&self) -> IconName {
        if self.prefs.fa {
            IconName::ArrowRight
        } else {
            IconName::ArrowLeft
        }
    }

    fn title_bar(&self, height: f32) -> gpui_component::TitleBar {
        gpui_component::TitleBar::new()
            .h(px(height))
            .pl(px(WINDOW_INSET))
            .bg(rgb(colors().canvas))
            .border_color(rgb(colors().edge))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(assets::artwork("motarjem.svg").size(px(30.)).flex_none())
                    .child(
                        h_flex()
                            .flex_none()
                            .gap(px(6. * self.scale()))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                                self.tr("Motarjem", "مترجم"),
                                16.,
                                colors().ink,
                                180.,
                            )))
                            .child(
                                div()
                                    .text_size(px(13. * self.scale()))
                                    .text_color(rgb(colors().soft))
                                    .child(concat!("v", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    .when_some(
                        self.video.as_ref().and_then(|p| p.file_name()),
                        |v, name| {
                            v.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(colors().soft))
                                    .truncate()
                                    .child(name.to_string_lossy().into_owned()),
                            )
                        },
                    ),
            )
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let studio = self.tab == Tab::Studio;
        h_flex()
            .flex_none()
            .h(px(52. * self.scale()))
            .px(px(WINDOW_INSET))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(colors().edge))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .when(!studio, |v| {
                v.child(
                    self.button(
                        "back-to-editor",
                        self.tr("Back to editor", "بازگشت به ویرایشگر"),
                        false,
                        self.busy,
                    )
                    .ghost()
                    .icon(self.back_icon())
                    .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Studio, w, cx))),
                )
            })
            .when(studio && self.video.is_some(), |v| {
                v.child(
                    self.button(
                        "open",
                        self.tr("Open video", "باز کردن ویدیو"),
                        false,
                        self.busy,
                    )
                    .icon(IconName::FolderOpen)
                    .on_click(cx.listener(|s, _, w, cx| s.browse(w, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                self.control("light-mode")
                    .ghost()
                    .tab_stop(true)
                    .named(self.tr("Light mode", "حالت روشن"))
                    .checked(self.prefs.light_mode)
                    .disabled(colors().contrast)
                    .icon(if self.prefs.light_mode {
                        IconName::Moon
                    } else {
                        IconName::Sun
                    })
                    .tooltip(if colors().contrast {
                        self.tr(
                            "Windows contrast theme is active",
                            "پوستهٔ کنتراست ویندوز فعال است",
                        )
                    } else if self.prefs.light_mode {
                        self.tr("Switch to dark mode", "تغییر به حالت تیره")
                    } else {
                        self.tr("Switch to light mode", "تغییر به حالت روشن")
                    })
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_theme(cx))),
            )
            .child(
                self.button("lang", self.tr("فارسی", "English"), false, self.busy)
                    .ghost()
                    .icon(IconName::Globe)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.prefs.fa = !s.prefs.fa;
                        s.persist();
                        cx.notify()
                    })),
            )
            .when(studio, |v| {
                v.child(
                    self.button(
                        "downloads",
                        self.tr("Downloads", "دانلودها"),
                        false,
                        self.busy,
                    )
                    .icon(IconName::Settings2)
                    .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Models, w, cx))),
                )
            })
            .when(studio && !self.cues.is_empty(), |v| {
                v.child(
                    self.button(
                        "export",
                        self.tr("Export MP4", "خروجی MP4"),
                        true,
                        self.busy,
                    )
                    .tooltip(self.tr(
                        "Save a vertical video with captions that can’t be turned off.",
                        "ذخیرهٔ ویدیوی عمودی با زیرنویس چسبیده",
                    ))
                    .on_click(cx.listener(|s, _, w, cx| s.save(false, w, cx))),
                )
            })
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let mut foot = h_flex()
            .flex_none()
            .min_h(px(48.))
            .py_2()
            .px(px(WINDOW_INSET))
            .gap(px(12.))
            .border_t_1()
            .border_color(rgb(colors().edge))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                svg()
                    .path("diamond.svg")
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(if self.error {
                        colors().error
                    } else if self.busy {
                        colors().accent
                    } else {
                        colors().focus
                    })),
            );
        if let Some((progress, total)) = &self.progress {
            let done = progress.done.load(Ordering::Relaxed);
            let cancel = progress.clone();
            foot = foot
                .child(self.text(self.status_text(), 14., colors().soft, 305.))
                .child(
                    v_flex()
                        .flex_none()
                        .gap(px(4.))
                        .text_size(px(13. * self.scale()))
                        .child(self.number(&format!("{} / {}", amount(done), amount(*total))))
                        .child(
                            h_flex()
                                .h(px(5.))
                                .rounded_full()
                                .bg(rgb(colors().track))
                                .when(self.prefs.fa, |v| v.justify_end())
                                .child(
                                    div().h_full().rounded_full().bg(colors().progress()).w(
                                        relative(done.min(*total) as f32 / (*total).max(1) as f32),
                                    ),
                                ),
                        ),
                )
                .child(
                    self.button("cancel", self.tr("Cancel", "لغو"), false, false)
                        .small()
                        .on_click(move |_, _, _| cancel.cancel.store(true, Ordering::Relaxed)),
                );
        } else {
            foot = foot
                .child(self.text(
                    self.status_text(),
                    14.,
                    if self.error {
                        colors().error
                    } else {
                        colors().soft
                    },
                    730.,
                ))
                .when_some(self.details.clone(), |v, detail| {
                    v.child(
                        self.button("details", self.tr("Details", "جزئیات"), false, false)
                            .small()
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let dialog = MessageDialog::new()
                                    .set_parent(&dialogs::Parent(w))
                                    .set_title("Motarjem")
                                    .set_description(&detail);
                                s.dialog(cx, move || dialog.show(), |_, _, _| {});
                            })),
                    )
                })
                .when_some(self.output.clone(), |v, p| {
                    v.child(
                        self.button(
                            "show",
                            self.tr("Show in folder", "نمایش در پوشه"),
                            false,
                            false,
                        )
                        .small()
                        .on_click(move |_, _, cx| cx.reveal_path(&p)),
                    )
                });
        }
        foot.child(div().flex_1())
            .child(self.zoom_controls(cx))
            .when_some(self.update_button(cx), |v, b| v.child(b))
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.access.begin(window, cx);
        // Keep only the current and previous layout pass. Rows measured for
        // overdraw can re-enter view without rasterizing the text twice.
        self.lines.retain(|_, line| {
            if std::mem::take(&mut line.used) {
                return true;
            }
            release_image(line.image.clone(), cx);
            false
        });
        let title_height = (38. * self.scale()).max(36.);
        titlebar::install(window, title_height);
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let needs_tools =
            self.tab == Tab::Studio && self.video.is_some() && !self.db.ready("video");
        let captions = !self.cues.is_empty();
        let setup = !captions && (self.video.is_none() || needs_tools);
        v_flex()
            .id("studio")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(colors().canvas))
            .text_color(rgb(colors().ink))
            .text_size(px(15. * self.scale()))
            .on_drop(cx.listener(|s, files: &ExternalPaths, _, cx| {
                if let Some(file) = files.paths().first() {
                    s.open(file.clone(), cx)
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if s.edit_shortcut(e, cx) {
                    if s.draft.is_none() {
                        w.focus(&s.focus);
                    }
                    cx.stop_propagation();
                    return;
                }
                if s.drag.is_some() && e.keystroke.key == "escape" {
                    s.cancel_drag(cx);
                    cx.stop_propagation();
                    return;
                }
                if s.tab == Tab::Studio && !s.busy {
                    if (s.fill.open || s.effect_color.open) && e.keystroke.key == "escape" {
                        s.finish_fill(cx);
                        s.fill.close();
                        s.effect_color.close();
                        cx.notify();
                        cx.stop_propagation();
                        return;
                    }
                    if (s.fill.editing_hex(w, cx) || s.effect_color.editing_hex(w, cx))
                        && !e.keystroke.modifiers.control
                    {
                        return;
                    }
                }
                if s.tab == Tab::Studio
                    && s.draft.is_none()
                    && !s.busy
                    && s.timeline.duration() > 0
                    && e.keystroke.modifiers == Modifiers::default()
                {
                    let focused = s.seek_focus.is_focused(w);
                    let time = match e.keystroke.key.as_str() {
                        "left" | "down" if focused => {
                            Some(s.timeline.position().saturating_sub(1000))
                        }
                        "right" | "up" if focused => {
                            Some(s.timeline.position().saturating_add(1000))
                        }
                        "home" if focused => Some(0),
                        "end" if focused => Some(s.timeline.duration()),
                        "pageup" => s.timeline.previous_cue(&s.cues),
                        "pagedown" => s.timeline.next_cue(&s.cues),
                        _ => None,
                    };
                    if let Some(time) = time {
                        s.seek(time, cx);
                        cx.stop_propagation();
                        return;
                    }
                }
                if !e.keystroke.modifiers.control {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "-" => s.zoom(-10, w, cx),
                    "=" | "+" => s.zoom(10, w, cx),
                    "0" => s.zoom(0, w, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                s.drag_move(e, cx);
                if e.dragging() {
                    s.move_fill(e.position, false, w, cx);
                    s.move_slider(e.position.x, false, cx);
                } else {
                    s.sliders.cancel_drag(cx);
                    s.finish_fill(cx);
                }
            }))
            .capture_any_mouse_up(cx.listener(|s, e: &MouseUpEvent, w, cx| {
                if e.button == MouseButton::Left {
                    s.move_fill(e.position, true, w, cx);
                    s.move_slider(e.position.x, true, cx);
                    s.end_drag(e.position, cx)
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, w, cx| {
                    s.move_fill(e.position, true, w, cx);
                    s.move_slider(e.position.x, true, cx);
                    s.end_drag(e.position, cx);
                }),
            )
            .child(self.title_bar(title_height))
            .child(self.header(cx))
            .child(if self.tab != Tab::Studio {
                self.downloads(window.viewport_size(), cx)
            } else if setup {
                self.video_setup(window, cx)
            } else {
                self.workspace(needs_tools, cx)
            })
            .child(
                self.access
                    .expose(
                        "status",
                        accesskit::Role::Status,
                        self.status_text(),
                        self.footer(cx),
                    )
                    .live(self.error)
                    .progress(self.progress.as_ref()),
            )
    }
}
