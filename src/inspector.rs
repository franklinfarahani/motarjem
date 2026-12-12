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
}

impl Drag {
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
    pub(super) fn drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        if !e.dragging() {
            self.drag = None;
            self.style.caption_x = self.prefs.caption_x;
            self.style.caption_y = self.prefs.caption_y;
            cx.notify();
            return;
        }
        (self.style.caption_x, self.style.caption_y) = drag.at(e.position);
        cx.notify();
    }

    pub(super) fn end_drag(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take() {
            let (x, y) = drag.at(p);
            self.place(x, y, cx);
        }
    }

    fn place(&mut self, x: u8, y: u8, cx: &mut Context<Self>) {
        self.style.caption_x = x;
        self.style.caption_y = y;
        if (x, y) != (self.prefs.caption_x, self.prefs.caption_y) {
            self.prefs.caption_x = x;
            self.prefs.caption_y = y;
            self.persist();
            if self.video.is_some() && (self.selected.is_some() || self.playing.is_some()) {
                self.preview(cx);
            }
        }
        cx.notify();
    }

    pub(super) fn caption_canvas(
        &self,
        mut screen: Div,
        w: f32,
        h: f32,
        cx: &Context<Self>,
    ) -> Div {
        let anchor = (self.style.caption_x, self.style.caption_y);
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
        } else if self.frame.is_some()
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
                .hover(|v| v.border_color(rgb(LILAC)))
                .when(dragging, |v| v.border_color(rgb(LILAC)))
                .cursor(if dragging {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        s.drag = Some(Drag {
                            start: e.position,
                            size: (w, h),
                            anchor,
                        });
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
    fn tool(&self, id: &'static str, tip: &'static str, selected: bool, cx: &App) -> Button {
        let color = if selected { 0x414064 } else { PANEL };
        Button::new(id)
            .small()
            .tab_stop(true)
            .tooltip(tip)
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(rgb(color).into())
                    .border(rgb(color).into())
                    .foreground(rgb(if selected { LILAC } else { INK }).into())
                    .hover(rgb(0x37435b).into())
                    .active(rgb(0x514780).into()),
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
            .bg(rgb(PANEL))
            .rounded(px(6.))
    }

    fn axis(&self, horizontal: bool, cx: &Context<Self>) -> Div {
        let (x, y) = (self.style.caption_x, self.style.caption_y);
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
                .disabled(self.busy || value == at)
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
                    .child(div().text_color(rgb(SOFT)).child(axis))
                    .child(self.number(&format!("{value}%"))),
            )
            .child(step(plus, more, IconName::Plus, (value + 1).min(hi)))
    }

    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let frac = (self.position as f32 / self.duration.max(1) as f32).clamp(0., 1.);
        let playing = self.playing.is_some();
        let mut frames = self.segment();
        for (id, tip, crop) in [
            (
                "fit.svg",
                self.tr("Fit • Blurred background", "کامل با پس‌زمینهٔ محو"),
                false,
            ),
            (
                "fill.svg",
                self.tr("Fill • Center crop", "برش از وسط"),
                true,
            ),
        ] {
            frames = frames.child(
                self.tool(id, tip, self.style.crop == crop, cx)
                    .icon(Icon::default().path(id))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.style.crop = crop;
                        s.preview(cx)
                    })),
            );
        }
        let mut colors = self.segment();
        for (id, tip, gold, color) in [
            ("white", self.tr("White", "سفید"), false, 0xffffff),
            ("gold", self.tr("Gold", "طلایی"), true, 0xffde45),
        ] {
            let active = self.style.yellow == gold;
            colors = colors.child(
                self.tool(id, tip, active, cx)
                    .child(
                        div()
                            .size(px(16.))
                            .rounded(px(4.))
                            .bg(rgb(color))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(active, |v| {
                                v.child(Icon::new(IconName::Check).text_color(rgb(CANVAS)).xsmall())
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
            align = align.child(
                self.tool(id, tip, self.style.caption_y == y, cx)
                    .icon(Icon::default().path(id))
                    .on_click(cx.listener(move |s, _, _, cx| s.place(s.style.caption_x, y, cx))),
            );
        }
        let group = |en, fa, controls: Div| {
            v_flex()
                .gap(px(4.))
                .when(self.prefs.fa, |v| v.items_end())
                .child(div().font_weight(FontWeight::MEDIUM).child(self.text(
                    self.tr(en, fa),
                    11.,
                    SOFT,
                    110.,
                )))
                .child(controls)
        };
        let row = || {
            h_flex()
                .w_full()
                .justify_between()
                .when(self.prefs.fa, |v| v.flex_row_reverse())
        };
        v_flex()
            .w(px(334. * self.scale().clamp(1., 1.15)))
            .max_w_full()
            .gap(px(6.))
            .child(
                div()
                    .id("seek")
                    .track_scroll(&self.timeline)
                    .cursor_pointer()
                    .py(px(4.))
                    .child(
                        div().h(px(4.)).w_full().rounded_full().bg(rgb(EDGE)).child(
                            div()
                                .h_full()
                                .w(relative(frac))
                                .rounded_full()
                                .bg(rgb(LILAC)),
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
            .child(
                h_flex()
                    .justify_between()
                    .w_full()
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
                            .text_size(px(12. * self.scale()))
                            .child(self.number(&format!(
                                "{}  /  {}",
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
                    ),
            )
            .child(div().h_px().bg(rgb(EDGE)).my(px(2.)))
            .child(
                row()
                    .child(group("Frame", "قاب", frames))
                    .child(group("Color", "رنگ", colors))
                    .child(group("Position", "موقعیت", align)),
            )
            .child(
                row()
                    .child(self.axis(true, cx))
                    .child(self.axis(false, cx))
                    .child(
                        self.tool(
                            "reset-position",
                            self.tr("Reset position", "بازنشانی موقعیت"),
                            false,
                            cx,
                        )
                        .icon(IconName::Undo2)
                        .on_click(cx.listener(|s, _, _, cx| s.place(50, 75, cx))),
                    ),
            )
    }
}

#[::core::prelude::v1::test]
fn drag_preserves_grab_offset_and_clamps_to_frame() {
    let drag = Drag {
        start: point(px(80.), px(160.)),
        size: (225., 400.),
        anchor: (50, 75),
    };
    assert_eq!(drag.at(drag.start), (50, 75));
    assert_eq!(drag.at(point(px(125.), px(60.))), (70, 50));
    assert_eq!(drag.at(point(px(-500.), px(700.))), (20, 85));
    assert_eq!(drag.at(point(px(700.), px(-500.))), (80, 15));
}
