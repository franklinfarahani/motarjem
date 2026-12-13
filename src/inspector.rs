use super::*;
use std::borrow::Cow;

pub(super) struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let d = match path {
            "play.svg" => "M6 4 20 12 6 20Z",
            "pause.svg" => "M8 5v14M16 5v14",
            "volume.svg" => "M3 9h4l5-4v14l-5-4H3z M15 9q3 3 0 6 M18 6q6 6 0 12",
            "mute.svg" => "M3 9h4l5-4v14l-5-4H3z M16 10l5 5m0-5-5 5",
            "pencil.svg" => "M3 21l1-5L16.5 3.5a2.83 2.83 0 0 1 4 4L8 20z M14 6l4 4",
            "fit.svg" => "M7 6V3h10v3M7 18v3h10v-3M3 9h18v6H3z",
            "fill.svg" => "M5 3v14a2 2 0 0 0 2 2h14M3 5h14a2 2 0 0 1 2 2v14",
            "top.svg" => "M3 4h18M8 8v11M16 8v7",
            "middle.svg" => "M3 12h18M8 4v16M16 7v10",
            "bottom.svg" => "M3 20h18M8 5v11M16 9v7",
            "update.svg" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0M12 16V8m-4 4 4-4 4 4",
            _ => return gpui_component_assets::Assets.load(path),
        };
        Ok(Some(Cow::Owned(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-linecap="round" stroke-linejoin="round" stroke-width="2"><path d="{d}"/></svg>"#).into_bytes())))
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_component_assets::Assets.list(path)
    }
}

pub(super) struct Overlay {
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

pub(super) struct Drag {
    start: Point<Pixels>,
    size: (f32, f32),
    anchor: (u8, u8),
    current: (u8, u8),
}

impl Drag {
    pub(super) fn new(start: Point<Pixels>, size: (f32, f32), anchor: (u8, u8)) -> Self {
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
    // Pointer motion is transient. Only a completed gesture changes the draft style.
    fn caption_position(&self) -> (u8, u8) {
        self.drag
            .as_ref()
            .map_or((self.style.caption_x, self.style.caption_y), |d| d.current)
    }

    pub(super) fn cancel_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        if !e.dragging() {
            self.cancel_drag(cx);
            return;
        }
        drag.current = drag.at(e.position);
        cx.notify();
    }

    pub(super) fn end_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            let (x, y) = drag.at(p);
            self.place(x, y, cx);
        }
    }

    pub(super) fn position_changed(&self) -> bool {
        (self.style.caption_x, self.style.caption_y) != (self.prefs.caption_x, self.prefs.caption_y)
    }

    pub(super) fn restore_position(&mut self) {
        self.style.caption_x = self.prefs.caption_x;
        self.style.caption_y = self.prefs.caption_y;
    }

    pub(super) fn save_position(&mut self) -> bool {
        let mut next = self.prefs.clone();
        next.caption_x = self.style.caption_x;
        next.caption_y = self.style.caption_y;
        if let Err(error) = self.db.save(&next) {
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
            return false;
        }
        self.prefs = next;
        true
    }

    fn place(&mut self, x: u8, y: u8, cx: &mut Context<Self>) {
        cx.notify();
        if (x, y) == (self.style.caption_x, self.style.caption_y) {
            return;
        }
        (self.style.caption_x, self.style.caption_y) = (x, y);
        if self.draft.is_none() {
            if !self.save_position() {
                self.restore_position();
                return;
            }
            self.position_saved();
        }
        if self.video.is_some() && (self.selected.is_some() || self.playing.is_some()) {
            self.preview(cx);
        }
    }

    pub(super) fn caption_canvas(
        &self,
        mut screen: Div,
        w: f32,
        h: f32,
        cx: &Context<Self>,
    ) -> Div {
        let anchor = self.caption_position();
        let x = anchor.0 as f32 / 100.;
        let y = anchor.1 as f32 / 100.;
        let [left, top, width, height] = if self.video.is_none() {
            screen = screen.child(
                img(self.sample.clone())
                    .absolute()
                    .left(px(w * (x - 0.5)))
                    .top(px(h * (y - 0.026)))
                    .w(px(w))
                    .h(px(w * 67. / 720.)),
            );
            [x - 0.32, y - 0.026, 0.64, 0.052]
        } else if let Some(layer) = &self.overlay {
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
        } else if self.draft.is_none()
            && self.frame.is_some()
            && self
                .selected
                .is_some_and(|i| !self.cues[i].text.trim().is_empty())
        {
            // Playing frames already contain libass text. Pause on grab and
            // replace the frame with the independently movable layer.
            [x - 0.42, y - 0.07, 0.84, 0.14]
        } else {
            return screen;
        };
        if self.busy && self.draft.is_none() {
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
    fn tool(
        &self,
        id: &'static str,
        tip: &'static str,
        selected: bool,
        cx: &App,
    ) -> accessibility::Control {
        let color = if selected {
            colors().selected
        } else {
            colors().panel
        };
        self.control(id)
            .small()
            .tab_stop(true)
            .tooltip(tip)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(rgb(color).into())
                    .border(rgb(color).into())
                    .foreground(
                        rgb(if selected {
                            colors().on_selected
                        } else {
                            colors().ink
                        })
                        .into(),
                    )
                    .hover(rgb(if colors().contrast { color } else { 0x37435b }).into())
                    .active(rgb(if colors().contrast { color } else { 0x514780 }).into()),
            )
            .rounded(px(4.))
            .size(px((26. * self.scale()).clamp(24., 34.)))
            .p_0()
            .disabled(self.busy)
    }

    fn segment(&self) -> Div {
        h_flex()
            .gap(px(2.))
            .p(px(2.))
            .bg(rgb(colors().panel))
            .rounded(px(6.))
    }

    fn axis(&self, horizontal: bool, cx: &Context<Self>) -> Div {
        let (x, y) = self.caption_position();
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
                .disabled((self.busy && self.draft.is_none()) || value == at)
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
                    .w(px(52. * self.scale().min(1.25)))
                    .gap(px(5.))
                    .text_size(px(12. * self.scale().min(1.25)))
                    .child(div().text_color(rgb(colors().soft)).child(axis))
                    .child(self.number(&format!("{value}%"))),
            )
            .child(step(plus, more, IconName::Plus, (value + 1).min(hi)))
    }

    pub(super) fn playback(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let frac = (self.position as f32 / self.duration.max(1) as f32).clamp(0., 1.);
        let playing = self.playing.is_some();

        v_flex()
            .w_full()
            .gap(px(4.))
            .child(
                self.access
                    .expose(
                        "seek",
                        accesskit::Role::Slider,
                        self.tr("Playback position", "موقعیت پخش"),
                        div()
                            .id("seek")
                            .when(!self.busy && self.duration > 0, |v| {
                                v.track_focus(&self.seek_focus).cursor_pointer()
                            })
                            .border_1()
                            .border_color(transparent_black())
                            .rounded_md()
                            .focus(|v| v.border_color(rgb(colors().focus)))
                            .h(px(26.))
                            .px(px(7.))
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .id("seek-track")
                                    .track_scroll(&self.timeline)
                                    .relative()
                                    .h(px(4.))
                                    .w_full()
                                    .rounded_full()
                                    .bg(rgb(colors().track))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(frac))
                                            .rounded_full()
                                            .bg(rgb(colors().primary)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .left(relative(frac))
                                            .ml(px(-5.))
                                            .top(px(-5.))
                                            .w(px(10.))
                                            .h(px(14.))
                                            .rounded(px(3.))
                                            .border_1()
                                            .border_color(rgb(colors().canvas))
                                            .bg(rgb(colors().ink)),
                                    ),
                            )
                            .on_click(cx.listener(|s, e: &ClickEvent, _, cx| {
                                let bounds = s.timeline.bounds();
                                let ratio = (f32::from(e.position().x - bounds.origin.x)
                                    / f32::from(bounds.size.width).max(1.))
                                .clamp(0., 1.);
                                s.seek((ratio * s.duration as f32) as u64, cx);
                            })),
                    )
                    .slider(self, cx),
            )
            .child(
                h_flex()
                    .justify_between()
                    .w_full()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(
                        self.tool(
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
                        .disabled(self.duration == 0 || self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.play(cx))),
                    )
                    .child(
                        div()
                            .text_size(px(if narrow {
                                (12. * self.scale()).min(17.)
                            } else {
                                12. * self.scale()
                            }))
                            .child(self.number(&format!(
                                "{} / {}",
                                clock(self.position),
                                clock(self.duration)
                            ))),
                    )
                    .child(
                        self.tool(
                            "mute",
                            if self.mute {
                                self.tr("Unmute", "وصل صدا")
                            } else {
                                self.tr("Mute", "قطع صدا")
                            },
                            false,
                            cx,
                        )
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
                    )
                    .child(
                        self.pill(
                            "style",
                            self.tr("Style", "ظاهر"),
                            self.show_style,
                            false,
                            cx,
                        )
                        .small()
                        .when(!narrow || self.prefs.zoom < 120, |b| {
                            b.icon(if self.show_style {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            })
                        })
                        .tab_stop(true)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_style = !s.show_style;
                            cx.notify();
                        })),
                    )
                    .when(!self.expanded, |v| {
                        v.child(
                            self.tool(
                                "expand-preview",
                                self.tr("Expand preview", "بزرگ‌نمایی پیش‌نمایش"),
                                false,
                                cx,
                            )
                            .disabled(false)
                            .icon(IconName::Maximize)
                            .on_click(cx.listener(|s, _, w, cx| s.toggle_preview(w, cx))),
                        )
                    }),
            )
    }

    pub(super) fn inspector(&self, side: bool, cx: &Context<Self>) -> Div {
        let option_icon = |path, active| {
            div()
                .relative()
                .flex()
                .child(Icon::default().path(path).small())
                .when(active, |v| {
                    v.child(
                        div()
                            .absolute()
                            .right(px(-4.))
                            .bottom(px(-4.))
                            .flex()
                            .rounded_full()
                            .bg(rgb(colors().on_selected))
                            .child(
                                Icon::new(IconName::Check)
                                    .size(px(11.))
                                    .text_color(rgb(colors().selected)),
                            ),
                    )
                })
        };
        let mut frames = self.segment();
        for (id, tip, crop) in [
            (
                "fit.svg",
                self.tr(
                    "Fit • Show the whole video with a blurred background",
                    "نمایش کامل ویدیو با پس‌زمینهٔ محو",
                ),
                false,
            ),
            (
                "fill.svg",
                self.tr(
                    "Fill • Crop the edges to fill the frame",
                    "پر کردن قاب با برش لبه‌های ویدیو",
                ),
                true,
            ),
        ] {
            let active = self.style.crop == crop;
            frames = frames.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .child(option_icon(id, active))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.style.crop = crop;
                        s.preview(cx)
                    })),
            );
        }
        let mut swatches = self.segment();
        for (id, tip, gold, color) in [
            ("white", self.tr("White", "سفید"), false, 0xffffff),
            ("gold", self.tr("Gold", "طلایی"), true, 0xffde45),
        ] {
            let active = self.style.yellow == gold;
            swatches = swatches.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .bg(rgb(color))
                            .when(self.busy, |v| v.opacity(0.42))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(active, |v| {
                                v.child(
                                    Icon::new(IconName::Check)
                                        .text_color(rgb(0x101622))
                                        .xsmall(),
                                )
                            }),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.style.yellow = gold;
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
            let active = self.caption_position().1 == y;
            align = align.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .disabled(self.busy && self.draft.is_none())
                    .child(option_icon(id, active))
                    .on_click(cx.listener(move |s, _, _, cx| s.place(s.style.caption_x, y, cx))),
            );
        }
        let group = |en, fa, controls: Div| {
            v_flex()
                .gap(px(4.))
                .when(self.prefs.fa, |v| v.items_end())
                .child(div().font_weight(FontWeight::MEDIUM).child(self.text(
                    self.tr(en, fa),
                    13.,
                    colors().ink,
                    150.,
                )))
                .child(controls)
        };
        let row = || {
            h_flex()
                .w_full()
                .justify_between()
                .when(self.prefs.fa, |v| v.flex_row_reverse())
        };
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
            .disabled(self.busy && self.draft.is_none())
            .icon(IconName::Undo2)
            .on_click(cx.listener(|s, _, _, cx| s.place(50, 75, cx)));
        let frame = group("Frame", "قاب", frames);
        let color = group("Color", "رنگ", swatches);
        let position = group("All captions", "همهٔ زیرنویس‌ها", align);
        if side {
            return v_flex()
                .flex_none()
                .w(px(164.))
                .gap(px(10.))
                .items_center()
                .child(row().child(frame).child(color))
                .child(row().items_end().child(position).child(reset))
                .child(self.axis(true, cx))
                .child(self.axis(false, cx));
        }
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(div().h_px().bg(rgb(colors().edge)).my(px(2.)))
            .child(row().child(frame).child(color).child(position))
            .child(
                row()
                    .child(self.axis(true, cx))
                    .child(self.axis(false, cx))
                    .child(reset),
            )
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
    pub(super) fn check_draft_placement(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let start = point(px(50.), px(75.));
        let end = point(px(65.), px(50.));
        self.place(50, 75, cx);
        self.persist();
        self.edit(0, w, cx);
        self.drag = Some(Drag::new(start, (100., 100.), (50, 75)));
        self.end_drag(end, cx);
        assert_eq!(self.caption_position(), (65, 50));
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
        assert_eq!(self.caption_position(), (50, 75));
        self.drag_move(&MouseMoveEvent::default(), cx);
        self.end_drag(start, cx);
        assert_eq!(self.caption_position(), (65, 50));
        self.finish_edit(false, cx);
        assert_eq!(self.caption_position(), (50, 75));
        assert!(!self.has_unsaved_edits(cx));

        self.edit(0, w, cx);
        self.place(40, 20, cx);
        self.finish_edit(true, cx);
        let saved = self.db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (40, 20));
        assert!(!self.has_unsaved_edits(cx));

        self.edit(0, w, cx);
        self.place(60, 50, cx);
        let input = self.draft.as_ref().unwrap().1.clone();
        input.update(cx, |field, cx| {
            field.replace_text_in_range(Some(0..9), "سلام 123 🌍", w, cx);
        });
        let db = self.db.clone();
        self.db = Library(db.0.join("preferences.json")); // A file cannot be a directory.
        self.finish_edit(true, cx);
        assert!(self.error && self.busy && self.draft.is_some());
        assert_eq!(self.cues[0].text, "سلام دنیا");
        assert_eq!(self.caption_position(), (60, 50));
        assert_eq!(input.read(cx).value(), "سلام ۱۲۳ 🌍");
        self.db = db;
        self.finish_edit(true, cx);
        assert_eq!(self.cues[0].text, "سلام ۱۲۳ 🌍");
        assert!(self.edited && !self.error);
        let saved = self.db.load();
        assert_eq!((saved.caption_x, saved.caption_y), (60, 50));
        self.cues[0].text = "سلام دنیا".into();
        self.refresh_line(0, cx);
    }
}
