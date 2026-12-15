mod appearance;
mod fill;
mod sliders;
pub(in crate::studio) use fill::FillPicker;
pub(in crate::studio) use sliders::Sliders;

use super::draft;
use crate::studio::{
    Status, Studio, Tab,
    view::{ScrollRow, scroll_area},
    windows::{accessibility, palette::colors},
};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{Icon, IconName, Sizable, button::*, h_flex, v_flex};
use motarjem::{
    library::Library,
    media::{self, Cue, Style, clock},
};
use std::sync::Arc;

pub(in crate::studio) struct Overlay {
    pub image: Arc<RenderImage>,
    pub near_edge: bool,
    anchor: (u8, u8),
    // Tight text bounds in fractions of the video, including wrapped lines.
    bounds: [f32; 4],
}

impl Overlay {
    pub fn render(db: &Library, cue: &Cue, style: &Style) -> anyhow::Result<Self> {
        let layer = media::caption_layer(db, cue, style)?;
        let (mut l, mut t, mut r, mut b) = (540, 960, 0, 0);
        for (x, y, p) in layer.enumerate_pixels() {
            if p[3] > 16 {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x + 1);
                b = b.max(y + 1);
            }
        }
        anyhow::ensure!(l < r && t < b, "Empty caption layer");
        Ok(Self {
            // Include a small margin because the frame can cut between lines of text.
            near_edge: l < 10 || t < 20 || r > 530 || b > 940,
            image: Arc::new(RenderImage::new([image::Frame::new(layer)])),
            anchor: (style.caption_x, style.caption_y),
            bounds: [
                l as f32 / 540.,
                t as f32 / 960.,
                (r - l) as f32 / 540.,
                (b - t) as f32 / 960.,
            ],
        })
    }
}

pub(in crate::studio) struct Drag {
    start: Point<Pixels>,
    size: (f32, f32),
    anchor: (u8, u8),
    current: (u8, u8),
}

impl Drag {
    pub(in crate::studio) fn new(start: Point<Pixels>, size: (f32, f32), anchor: (u8, u8)) -> Self {
        Self {
            start,
            size,
            anchor,
            current: anchor,
        }
    }

    fn at(&self, p: Point<Pixels>) -> (u8, u8) {
        let delta = p - self.start;
        let x = self.anchor.0 as f32 + 100. * f32::from(delta.x) / self.size.0;
        let y = self.anchor.1 as f32 + 100. * f32::from(delta.y) / self.size.1;
        (
            x.round().clamp(20., 80.) as u8,
            y.round().clamp(15., 85.) as u8,
        )
    }
}

impl Studio {
    fn placement(&self, cx: &App) -> (u8, u8) {
        self.draft
            .as_ref()
            .map_or((self.prefs.caption_x, self.prefs.caption_y), |input| {
                input.read(cx).draft.position
            })
    }

    pub(in crate::studio) fn caption_style(&self, cx: &App) -> Style {
        let (caption_x, caption_y) = self.placement(cx);
        Style {
            font: self.prefs.font.clone(),
            crop: self.crop,
            color: self.fill.color(),
            appearance: self.current_appearance(),
            caption_x,
            caption_y,
        }
    }

    // Pointer motion is transient until the gesture completes.
    fn caption_position(&self, cx: &App) -> (u8, u8) {
        self.drag
            .as_ref()
            .map_or_else(|| self.placement(cx), |d| d.current)
    }

    pub(in crate::studio) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    pub(in crate::studio) fn drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        if !e.dragging() {
            self.cancel_drag(cx);
            return;
        }
        drag.current = drag.at(e.position);
        cx.notify();
    }

    pub(in crate::studio) fn end_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            let (x, y) = drag.at(p);
            self.place(x, y, cx);
        }
    }

    pub(in crate::studio) fn position_error(&mut self, error: anyhow::Error) {
        let full = error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull);
        self.status(if full {
            Status(
                "Position not saved. Free up space on this PC and try again.",
                "موقعیت ذخیره نشد. کمی فضا روی رایانه خالی کنید و دوباره تلاش کنید.",
            )
        } else {
            Status(
                "Position not saved. Check that Motarjem can save settings.",
                "موقعیت ذخیره نشد. بررسی کنید که مترجم اجازهٔ ذخیرهٔ تنظیمات را دارد.",
            )
        });
        self.error = true;
    }

    fn place(&mut self, x: u8, y: u8, cx: &mut Context<Self>) {
        self.apply_position((x, y), false, cx);
    }

    fn reset_position(&mut self, cx: &mut Context<Self>) {
        self.apply_position((50, 75), self.draft.is_none(), cx);
    }

    fn apply_position(&mut self, position: (u8, u8), reset_layout: bool, cx: &mut Context<Self>) {
        cx.notify();
        if position != self.placement(cx) {
            if let Some(input) = &self.draft {
                input.update(cx, |input, _| input.draft.position = position);
            } else {
                if let Err(error) = draft::save_position(&self.db, &mut self.prefs, position) {
                    self.position_error(error);
                    return;
                }
                self.position_saved();
            }
        } else if !reset_layout {
            return;
        }
        if reset_layout {
            let defaults = media::Appearance::default();
            self.appearance.alignment = defaults.alignment;
            self.appearance.max_width = defaults.max_width;
        }
        if self.video.is_some() && (self.timeline.selected().is_some() || self.playing.is_some()) {
            self.preview(cx);
        }
    }

    pub(in crate::studio) fn caption_canvas(
        &self,
        mut screen: Div,
        w: f32,
        h: f32,
        cx: &Context<Self>,
    ) -> Div {
        let anchor = self.caption_position(cx);
        let x = anchor.0 as f32 / 100.;
        let y = anchor.1 as f32 / 100.;
        let [left, top, width, height] = if let Some(layer) = &self.overlay {
            let dx = x - layer.anchor.0 as f32 / 100.;
            let dy = y - layer.anchor.1 as f32 / 100.;
            screen = screen.child(
                img(layer.image.clone())
                    .absolute()
                    .left(px(w * dx))
                    .top(px(h * dy))
                    .w(px(w))
                    .h(px(h)),
            );
            let [l, t, a, b] = layer.bounds;
            [l + dx, t + dy, a, b]
        } else if self.draft.is_none() {
            // Playing frames already contain libass text. Pause on grab and
            // replace the frame with the independently movable layer.
            let region = self.appearance.wrap_region(anchor.0);
            [
                region.start as f32 / 1080.,
                y - 0.07,
                region.len() as f32 / 1080.,
                0.14,
            ]
        } else {
            return screen;
        };
        if self.position_disabled(cx) {
            return screen;
        }
        let dragging = self.drag.is_some();
        let handle = div().id("caption-handle");
        #[cfg(test)]
        let handle = handle.track_scroll(&self.caption_handle);
        screen.child(
            handle
                .absolute()
                .left(px(left * w - 5.))
                .top(px(top * h - 5.))
                .w(px(width * w + 10.))
                .h(px(height * h + 10.))
                .border_1()
                .border_color(transparent_black())
                .rounded_sm()
                .hover(|v| v.border_color(rgb(colors().accent)))
                .when(dragging, |v| v.border_color(rgb(colors().accent)))
                .cursor(if dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        if s.drag.is_some() {
                            return;
                        }
                        s.drag = Some(Drag::new(e.position, (w, h), anchor));
                        if s.video.is_some() && s.overlay.is_none() {
                            s.preview(cx)
                        }
                        cx.notify();
                    }),
                ),
        )
    }
}

impl Studio {
    // Playing frames contain the captions already, so an overlay isn't required.
    fn inspector_disabled(&self) -> bool {
        self.busy
            || self.frame.is_none()
            || self
                .timeline
                .selected()
                .and_then(|index| self.cues.get(index))
                .is_none_or(|cue| cue.text.trim().is_empty())
    }

    fn position_disabled(&self, cx: &App) -> bool {
        match &self.draft {
            Some(input) => self.frame.is_none() || input.read(cx).value().trim().is_empty(),
            None => self.inspector_disabled(),
        }
    }

    fn tool(
        &self,
        id: &'static str,
        tip: &'static str,
        selected: bool,
        cx: &App,
    ) -> accessibility::Control {
        self.toolbar_button(id, tip, selected, cx)
            .disabled(self.inspector_disabled())
    }

    fn toolbar_button_size(&self) -> f32 {
        (26. * self.scale()).clamp(24., 34.)
    }

    fn toolbar_button(
        &self,
        id: &'static str,
        tip: &'static str,
        selected: bool,
        cx: &App,
    ) -> accessibility::Control {
        let palette = colors();
        let color = if selected {
            palette.selected
        } else {
            palette.canvas
        };
        self.control(id)
            .small()
            .tab_stop(true)
            .tooltip(tip)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(rgb(color).into())
                    .border(rgb(if selected { palette.rim } else { color }).into())
                    .foreground(
                        rgb(if selected {
                            palette.on_selected
                        } else {
                            palette.ink
                        })
                        .into(),
                    )
                    .hover(rgb(palette.hover(selected)).into())
                    .active(rgb(palette.pressed(selected)).into()),
            )
            .rounded(px(6.))
            .size(px(self.toolbar_button_size()))
            .p_0()
    }

    fn inspector_label(&self, label: &'static str) -> Div {
        h_flex()
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(self.text(label, 12., colors().soft, 218.))
    }

    fn segment(&self) -> Div {
        h_flex()
            .gap(px(2.))
            .p(px(2.))
            .bg(rgb(colors().canvas))
            .rounded(px(6.))
    }

    fn axis(&self, horizontal: bool, cx: &Context<Self>) -> Div {
        let (x, y) = self.caption_position(cx);
        let (axis, value, lo, hi, minus, plus, less, more) = if horizontal {
            (
                "X",
                x,
                20,
                80,
                "x-minus",
                "x-plus",
                self.tr("Move left", "حرکت به چپ"),
                self.tr("Move right", "حرکت به راست"),
            )
        } else {
            (
                "Y",
                y,
                15,
                85,
                "y-minus",
                "y-plus",
                self.tr("Move up", "حرکت به بالا"),
                self.tr("Move down", "حرکت به پایین"),
            )
        };
        let step = |id, tip, icon, at| {
            self.tool(id, tip, false, cx)
                .icon(icon)
                .disabled(self.position_disabled(cx) || value == at)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if horizontal {
                        s.place(at, y, cx)
                    } else {
                        s.place(x, at, cx)
                    }
                }))
        };
        self.segment()
            .child(step(
                minus,
                less,
                IconName::Minus,
                value.saturating_sub(1).max(lo),
            ))
            .child(
                h_flex()
                    .justify_center()
                    .flex_1()
                    .gap(px(5.))
                    .text_size(px(12. * self.scale().min(1.25)))
                    .child(div().text_color(rgb(colors().axis_label)).child(axis))
                    .child(self.number(&format!("{value}%"))),
            )
            .child(step(plus, more, IconName::Plus, (value + 1).min(hi)))
    }

    const PLAYBACK_GAP: f32 = 4.;

    fn clock_size(&self) -> Pixels {
        px((12. * self.scale()).min(17.))
    }

    pub(in crate::studio) fn playback_min_size(&self, window: &Window) -> Size<f32> {
        // Reserve both timestamps at the duration's digit count so seeking never resizes the pane.
        let end = clock(self.timeline.duration()).replace(|c: char| c.is_ascii_digit(), "0");
        let text = self.number(&format!("{end} / {end}"));
        let run = window.text_style().to_run(text.len());
        let line = window
            .text_system()
            .shape_line(text.into(), self.clock_size(), &[run], None);
        let button = self.toolbar_button_size();
        size(
            f32::from(line.width).ceil() + 2. * (button + 8.),
            self.slider_height() + Self::PLAYBACK_GAP + button,
        )
    }

    pub(in crate::studio) fn playback(&self, cx: &Context<Self>) -> Div {
        let playing = self.playing.is_some();

        v_flex()
            .w_full()
            .gap(px(Self::PLAYBACK_GAP))
            .child(
                self.access
                    .expose(
                        "seek",
                        accesskit::Role::Slider,
                        self.tr("Playback position", "موقعیت پخش"),
                        self.seek_bar(cx),
                    )
                    .slider(self, cx),
            )
            .child(
                h_flex()
                    .justify_between()
                    .w_full()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(
                        self.toolbar_button(
                            "play",
                            if playing {
                                self.tr("Pause", "مکث")
                            } else {
                                self.tr("Play", "پخش")
                            },
                            true,
                            cx,
                        )
                        .icon(Icon::default().path(if playing { "pause.svg" } else { "play.svg" }))
                        .disabled(self.timeline.duration() == 0 || self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.play(cx))),
                    )
                    .child(
                        div()
                            .text_size(self.clock_size())
                            .whitespace_nowrap()
                            .child(self.number(&format!(
                                "{} / {}",
                                clock(self.playback_position()),
                                clock(self.timeline.duration())
                            ))),
                    )
                    .child(
                        self.toolbar_button(
                            "mute",
                            if self.mute {
                                self.tr("Unmute", "وصل صدا")
                            } else {
                                self.tr("Mute", "قطع صدا")
                            },
                            false,
                            cx,
                        )
                        .disabled(self.busy)
                        .icon(Icon::default().path(if self.mute {
                            "mute.svg"
                        } else {
                            "volume.svg"
                        }))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.mute = !s.mute;
                            if s.playing.is_some() {
                                s.stop();
                                s.play(cx)
                            }
                            cx.notify()
                        })),
                    ),
            )
    }

    pub(in crate::studio) fn inspector(&self, width: f32, cx: &Context<Self>) -> Div {
        let mut frames = self.segment().when(self.prefs.fa, |v| v.flex_row_reverse());
        for (id, label, tip, crop) in [
            (
                "fit.svg",
                self.tr("Fit", "کامل"),
                self.tr(
                    "Fit • Show the whole video with a blurred background",
                    "نمایش کامل ویدیو با پس‌زمینهٔ محو",
                ),
                false,
            ),
            (
                "fill.svg",
                self.tr("Fill", "برش"),
                self.tr(
                    "Fill • Crop the edges to fill the frame",
                    "پر کردن قاب با برش لبه‌های ویدیو",
                ),
                true,
            ),
        ] {
            let active = self.crop == crop;
            frames = frames.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .flex_1()
                    .icon(Icon::default().path(id))
                    .child(self.text(
                        label,
                        13.,
                        if active {
                            colors().on_selected
                        } else {
                            colors().ink
                        },
                        72.,
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.crop = crop;
                        s.preview(cx)
                    })),
            );
        }
        let mut align = self.segment();
        for (id, tip, y) in [
            ("top.svg", self.tr("Top", "بالا"), 20),
            ("middle.svg", self.tr("Middle", "وسط"), 50),
            ("bottom.svg", self.tr("Bottom", "پایین"), 75),
        ] {
            let active = self.caption_position(cx).1 == y;
            align = align.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .disabled(self.position_disabled(cx))
                    .flex_1()
                    .icon(Icon::default().path(id))
                    .on_click(cx.listener(move |s, _, _, cx| s.place(s.placement(cx).0, y, cx))),
            );
        }
        let reset = self
            .tool(
                "reset-position",
                self.tr(
                    "Reset position for all captions",
                    "بازنشانی موقعیت همهٔ زیرنویس‌ها",
                ),
                false,
                cx,
            )
            .disabled(self.position_disabled(cx))
            .icon(IconName::Undo2)
            .on_click(cx.listener(|s, _, _, cx| s.reset_position(cx)));
        let title = |id: &'static str, label: &'static str| {
            h_flex()
                .justify_between()
                .when(self.prefs.fa, |v| v.flex_row_reverse())
                .child(self.access.expose(
                    id,
                    accesskit::Role::Heading,
                    label,
                    div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        label,
                        13.,
                        colors().ink,
                        176.,
                    )),
                ))
        };
        let font = self
            .control("font")
            .small()
            .px(px(8.))
            .named(&self.prefs.font)
            .tooltip(format!(
                "{} • {}",
                self.tr("Choose caption font", "انتخاب قلم زیرنویس"),
                self.prefs.font
            ))
            .disabled(self.inspector_disabled())
            .child(
                h_flex()
                    .w(px(width - 48.))
                    .gap(px(8.))
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .when(self.prefs.zoom < 130, |v| {
                        v.child(Icon::new(IconName::ALargeSmall).small())
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px((13. * self.scale()).min(20.)))
                            .child(self.prefs.font.clone()),
                    )
                    .child(
                        Icon::new(if self.prefs.fa {
                            IconName::ChevronLeft
                        } else {
                            IconName::ChevronRight
                        })
                        .small(),
                    ),
            )
            .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Fonts, w, cx)));
        let section = || v_flex().gap(px(9.)).px(px(14.)).py(px(13.));
        let rows = [
            (
                "frame-tools",
                section()
                    .child(
                        title("frame-heading", self.tr("Frame", "قاب")).child(self.text(
                            "9:16",
                            12.,
                            colors().soft,
                            62.,
                        )),
                    )
                    .child(frames),
            ),
            (
                "preset-tools",
                section()
                    .child(title("preset-heading", self.tr("Presets", "پیش‌تنظیم‌ها")))
                    .child(self.presets(width, cx)),
            ),
            (
                "caption-tools",
                section()
                    .child(title(
                        "caption-heading",
                        self.tr("All captions", "همهٔ زیرنویس‌ها"),
                    ))
                    .child(font)
                    .child(self.typography(cx))
                    .child(self.fill_picker(cx))
                    .child(self.digits_toggle(width, cx)),
            ),
            (
                "effect-tools",
                section()
                    .child(title(
                        "effect-heading",
                        self.tr("Outline & Box", "حاشیه و پس‌زمینه"),
                    ))
                    .child(self.effects(cx)),
            ),
            (
                "position-tools",
                section()
                    .child(title("position-heading", self.tr("Position", "موقعیت")).child(reset))
                    .child(self.inspector_label(self.tr("Vertical position", "موقعیت عمودی")))
                    .child(align)
                    .child(if width >= 292. || self.prefs.zoom <= 90 {
                        h_flex()
                            .gap(px(6.))
                            .child(self.axis(true, cx).flex_1())
                            .child(self.axis(false, cx).flex_1())
                    } else {
                        v_flex()
                            .gap(px(9.))
                            .child(self.axis(true, cx))
                            .child(self.axis(false, cx))
                    })
                    .child(self.text_layout(cx)),
            ),
        ];
        let list = v_flex()
            .id("inspector")
            .when(self.inspector_disabled() && self.draft.is_none(), |v| {
                v.opacity(0.6)
            })
            .track_scroll(&self.inspector_scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(
                rows.into_iter()
                    .enumerate()
                    .map(|(index, (id, row))| ScrollRow {
                        index,
                        scroll: self.inspector_scroll.clone(),
                        row: row.id(id).flex_none().when(index > 0, |v| {
                            v.border_t_1().border_color(rgb(colors().edge))
                        }),
                    }),
            );
        scroll_area(list, &self.inspector_scroll)
            .flex_none()
            .flex_basis(px(width))
            .min_w_0()
            .bg(rgb(colors().panel))
            .border_l_1()
            .border_color(rgb(colors().edge))
    }
}

#[::core::prelude::v1::test]
fn drag_preserves_grab_offset_and_clamps_to_frame() {
    let drag = Drag::new(point(px(80.), px(160.)), (225., 400.), (50, 75));
    assert_eq!(drag.at(drag.start), (50, 75));
    assert_eq!(drag.at(point(px(125.), px(60.))), (70, 50));
    assert_eq!(drag.at(point(px(-500.), px(700.))), (20, 85));
    assert_eq!(drag.at(point(px(700.), px(-500.))), (80, 15));
}

#[cfg(test)]
impl Studio {
    // Run inside the native GPUI test, which owns a temporary preferences folder.
    pub(in crate::studio) fn check_draft_placement(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = point(px(50.), px(75.));
        let end = point(px(65.), px(50.));
        self.place(50, 75, cx);
        self.persist();
        self.edit(0, w, cx);
        self.drag = Some(Drag::new(start, (100., 100.), (50, 75)));
        self.end_drag(end, cx);
        assert_eq!(self.caption_position(cx), (65, 50));
        assert!(self.has_unsaved_edits(cx));
        self.persist(); // An unrelated preference write must not save the draft.
        let saved = self.db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (50, 75));

        // Interrupt a second drag. Its late release cannot replace the first one.
        self.drag = Some(Drag::new(end, (100., 100.), (65, 50)));
        self.drag_move(
            &MouseMoveEvent {
                position: start,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            },
            cx,
        );
        assert_eq!(self.caption_position(cx), (50, 75));
        self.drag_move(&MouseMoveEvent::default(), cx);
        self.end_drag(start, cx);
        assert_eq!(self.caption_position(cx), (65, 50));
        self.finish_edit(false, cx);
        assert_eq!(self.caption_position(cx), (50, 75));
        assert!(!self.has_unsaved_edits(cx));

        self.edit(0, w, cx);
        self.place(40, 20, cx);
        self.finish_edit(true, cx);
        let saved = self.db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (40, 20));
        assert!(!self.has_unsaved_edits(cx));

        self.edit(0, w, cx);
        self.place(60, 50, cx);
        let input = self.draft.as_ref().unwrap().clone();
        input.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..9), "سلام 123 🌍", w, cx);
        });
        let db = self.db.clone();
        self.db = Library(db.0.join("preferences.json")); // A file cannot be a directory.
        self.finish_edit(true, cx);
        assert!(self.error && self.busy && self.draft.is_some());
        assert_eq!(self.cues[0].text, "سلام دنیا");
        assert_eq!(self.caption_position(cx), (60, 50));
        assert_eq!(input.read(cx).value(), "سلام 123 🌍");
        self.db = db;
        self.finish_edit(true, cx);
        assert_eq!(self.cues[0].text, "سلام 123 🌍");
        assert!(self.edited && !self.error);
        let saved = self.db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (60, 50));

        // A failed reset must not silently change what the next export will render.
        self.appearance.alignment = media::Alignment::Right;
        self.appearance.max_width = 55;
        let original = self.appearance;
        let db = self.db.clone();
        self.db = Library(db.0.join("preferences.json"));
        self.reset_position(cx);
        assert!(self.error);
        assert_eq!(self.placement(cx), (60, 50));
        assert_eq!(self.appearance, original);
        self.db = db;
        self.reset_position(cx);
        assert_eq!(self.placement(cx), (50, 75));
        assert_eq!(self.appearance.alignment, media::Alignment::Center);
        assert_eq!(self.appearance.max_width, 80);
        self.cues[0].text = "سلام دنیا".into();
        self.refresh_line(0, cx);
    }
}
