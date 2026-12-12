use super::*;

impl Studio {
    fn scale(&self) -> f32 {
        self.prefs.zoom as f32 / 100. * 1.125
    }

    pub(super) fn number(&self, text: &str) -> String {
        if self.prefs.fa {
            media::persian_digits(text)
        } else {
            text.into()
        }
    }

    pub(super) fn refresh_line(&mut self, index: usize, cx: &mut Context<Self>) {
        let line = self
            .typesetter
            .borrow_mut()
            .line(&self.cues[index].text, self.scale());
        let (previous, _) = std::mem::replace(&mut self.lines[index], line);
        release_image(previous, cx);
    }

    pub(super) fn refresh_lines(&mut self, cx: &mut Context<Self>) {
        for (image, _) in self.lines.drain(..) {
            release_image(image, cx);
        }
        let scale = self.scale();
        let mut t = self.typesetter.borrow_mut();
        self.lines = self.cues.iter().map(|c| t.line(&c.text, scale)).collect();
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
        self.prefs.zoom = zoom;
        let rem = px(16. * self.scale());
        Theme::global_mut(cx).font_size = rem;
        window.set_rem_size(rem);
        for (_, (image, _, _)) in self.labels.borrow_mut().drain() {
            release_image(image, cx);
        }
        self.refresh_lines(cx);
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
            .border_1()
            .border_color(rgb(EDGE))
            .child(
                Button::new("zoom-out")
                    .ghost()
                    .small()
                    .label("−")
                    .disabled(level <= 80)
                    .tooltip(self.tr("Zoom out", "کوچک‌نمایی"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(-10, w, cx))),
            )
            .child(
                Button::new("zoom-reset")
                    .ghost()
                    .small()
                    .label(self.number(&format!("{level}%")))
                    .tooltip(self.tr("Reset zoom", "اندازهٔ پیش‌فرض"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(0, w, cx))),
            )
            .child(
                Button::new("zoom-in")
                    .ghost()
                    .small()
                    .label("+")
                    .disabled(level >= 150)
                    .tooltip(self.tr("Zoom in", "بزرگ‌نمایی"))
                    .on_click(cx.listener(|s, _, w, cx| s.zoom(10, w, cx))),
            )
    }

    fn placement(&self, compact: bool, cx: &Context<Self>) -> Div {
        let y = self.style.caption_y;
        let mut row = h_flex()
            .gap_1()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        for (id, label, at) in [
            ("higher", "↑", y.saturating_sub(5).max(15)),
            ("top", self.tr("Top", "بالا"), 20),
            ("middle", self.tr("Middle", "وسط"), 50),
            ("bottom", self.tr("Bottom", "پایین"), 75),
            ("lower", "↓", (y + 5).min(85)),
        ] {
            let arrow = matches!(id, "higher" | "lower");
            let tooltip = match id {
                "higher" => self.tr("Move captions up", "زیرنویس بالاتر"),
                "lower" => self.tr("Move captions down", "زیرنویس پایین‌تر"),
                _ => label,
            };
            row = row.child(
                self.pill(id, label, !arrow && at == y, cx)
                    .small()
                    .when(compact, |b| b.px(px(6.)))
                    .tooltip(tooltip)
                    .disabled(self.busy || (arrow && at == y))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.style.caption_y = at;
                        s.prefs.caption_y = at;
                        s.persist();
                        s.preview(cx);
                    })),
            );
        }
        row.child(
            div()
                .text_sm()
                .text_color(rgb(SOFT))
                .child(self.number(&format!("{y}%"))),
        )
    }

    // GPUI 0.2.2 on Windows doesn't lay out RTL glyphs correctly. Cache the shaped labels.
    pub fn text(&self, text: &str, size: f32, color: u32, max: f32) -> AnyElement {
        let size = (size * self.scale()).round();
        let localized;
        let text = if self.prefs.fa && text.contains(|c: char| c.is_ascii_digit()) {
            localized = media::persian_digits(text);
            &localized
        } else {
            text
        };
        if text.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c)) {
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
    pub fn button(&self, id: impl Into<ElementId>, text: &str, primary: bool) -> Button {
        let b = Button::new(id)
            .when(primary, |b| b.primary())
            .when(self.prefs.zoom >= 120, |b| b.compact());
        if text.is_ascii() || !text.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c)) {
            b.label(text.to_owned())
        } else {
            b.child(self.text(text, 14., if primary { CANVAS } else { INK }, 260.))
        }
    }
    pub fn pill(&self, id: &'static str, label: &str, on: bool, cx: &App) -> Button {
        self.button(id, label, false).custom(
            ButtonCustomVariant::new(cx)
                .color(rgb(if on { 0x383656 } else { CANVAS }).into())
                .foreground(rgb(if on { LILAC } else { SOFT }).into())
                .border(rgb(if on { 0x7566af } else { EDGE }).into())
                .hover(rgb(0x404361).into())
                .active(rgb(0x514780).into()),
        )
    }
    fn title_bar(&self) -> gpui_component::TitleBar {
        let mut logo = h_flex().gap(px(3.)).items_center().mr_1();
        for h in [11., 21., 30., 17., 24., 12.] {
            logo = logo.child(div().w(px(4.)).h(px(h)).rounded_full().bg(rgb(LILAC)));
        }
        gpui_component::TitleBar::new()
            .h(px((38. * self.scale()).max(36.)))
            .bg(rgb(CANVAS))
            .border_color(rgb(EDGE))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(logo)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        self.tr("Motarjem", "مترجم"),
                        16.,
                        INK,
                        180.,
                    )))
                    .when_some(
                        self.video.as_ref().and_then(|p| p.file_name()),
                        |v, name| {
                            v.child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(SOFT))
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
            .px(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(EDGE))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .when(studio && self.video.is_some(), |v| {
                v.child(
                    self.button("open", self.tr("Open video", "باز کردن ویدیو"), false)
                        .icon(IconName::FolderOpen)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, w, cx| s.browse(w, cx))),
                )
            })
            .child(div().flex_1())
            .child(
                self.button("lang", self.tr("فارسی", "English"), false)
                    .ghost()
                    .icon(IconName::Globe)
                    .disabled(self.busy)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.prefs.fa = !s.prefs.fa;
                        s.persist();
                        s.ready();
                        cx.notify()
                    })),
            )
            .child(
                self.button(
                    "downloads",
                    if studio {
                        self.tr("Downloads", "دانلودها")
                    } else {
                        self.tr("Back to editor", "بازگشت به ویرایشگر")
                    },
                    false,
                )
                .icon(if studio {
                    IconName::Settings2
                } else {
                    IconName::ArrowLeft
                })
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.switch(if studio { Tab::Models } else { Tab::Studio }, w, cx)
                })),
            )
            .when(studio && !self.cues.is_empty(), |v| {
                v.child(
                    self.button("export", self.tr("Export MP4", "خروجی ویدیو"), true)
                        .disabled(self.busy)
                        .on_click(cx.listener(|s, _, w, cx| s.save(false, w, cx))),
                )
            })
    }

    fn transport(&self, width: f32, cx: &Context<Self>) -> Div {
        let frac = (self.position as f32 / self.duration.max(1) as f32).clamp(0., 1.);
        let playing = self.playing.is_some();
        v_flex()
            .gap_2()
            .w(px(width.max(345. * self.scale()).min(590.)))
            .max_w_full()
            .px(px(9.))
            .child(
                div()
                    .id("seek")
                    .track_scroll(&self.timeline)
                    .cursor_pointer()
                    .py_1()
                    .child(
                        div().h(px(6.)).w_full().rounded_full().bg(rgb(EDGE)).child(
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
                    .child(
                        self.button(
                            "play",
                            if playing {
                                self.tr("Pause", "مکث")
                            } else {
                                self.tr("Play", "پخش")
                            },
                            true,
                        )
                        .px(px(13.))
                        .disabled(self.duration == 0 || self.busy)
                        .on_click(cx.listener(|s, _, _, cx| s.play(cx))),
                    )
                    .child(
                        div()
                            .font_family("Segoe UI")
                            .text_sm()
                            .child(self.number(&format!(
                                "{} / {}",
                                clock(self.position),
                                clock(self.duration)
                            ))),
                    )
                    .child(
                        self.button(
                            "mute",
                            if self.mute {
                                self.tr("Unmute", "وصل صدا")
                            } else {
                                self.tr("Mute", "قطع صدا")
                            },
                            false,
                        )
                        .small()
                        .px(px(10.))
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

    fn screen(&self, window: &Window, cx: &Context<Self>) -> Div {
        let loaded = self.video.is_some();
        let compact = f32::from(window.viewport_size().width) < 830. * self.scale();
        let height = (f32::from(window.viewport_size().height)
            - self.scale() * if loaded { 316. } else { 216. })
        .clamp(162., 820.)
        .min(f32::from(window.viewport_size().width) * 0.64);
        let width = height * 9. / 16.;
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded_xl()
            .bg(rgb(0x080c15))
            .flex()
            .items_center()
            .justify_center();
        if !loaded {
            screen = screen.child(img(self.poster.clone()).size_full()).child(
                div()
                    .absolute()
                    .top(relative(self.style.caption_y as f32 / 100. - 0.026))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(
                        img(self.sample.clone())
                            .w(px(width))
                            .h(px(width * 67. / 720.))
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        } else if let Some(frame) = self.frame.clone() {
            screen = screen.child(img(frame).size_full());
        } else {
            let msg = if self.error || !self.db.ready("video") {
                self.tr("Preview unavailable", "پیش‌نمایش در دسترس نیست")
            } else {
                self.tr("Loading…", "در حال بارگذاری…")
            };
            screen = screen.child(self.text(msg, 14., SOFT, width - 10.));
        }
        v_flex()
            .w(relative(0.44))
            .flex_none()
            .items_center()
            .justify_center()
            .gap_3()
            .when(compact, |v| v.gap(px(10.)))
            .bg(rgb(CANVAS))
            .child(screen)
            .when(!loaded, |v| {
                v.child(self.text(
                    self.tr("Shorts preview  •  9:16", "پیش‌نمایش ویدیوی کوتاه  •  ۹:۱۶"),
                    14.,
                    SOFT,
                    340.,
                ))
            })
            .when(loaded, |v| {
                v.child(self.transport(width, cx))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                self.pill("fit", self.tr("Fit", "کامل"), !self.style.crop, cx)
                                    .small()
                                    .when(compact, |b| b.px(px(10.)))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.style.crop = false;
                                        s.preview(cx)
                                    })),
                            )
                            .child(
                                self.pill("crop", self.tr("Fill", "برش"), self.style.crop, cx)
                                    .small()
                                    .when(compact, |b| b.px(px(10.)))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.style.crop = true;
                                        s.preview(cx)
                                    })),
                            )
                            .child(div().w_px().h_4().bg(rgb(EDGE)).mx_1())
                            .child(
                                self.pill(
                                    "white",
                                    self.tr("White", "سفید"),
                                    !self.style.yellow,
                                    cx,
                                )
                                .small()
                                .when(compact, |b| b.px(px(10.)))
                                .disabled(self.busy)
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.style.yellow = false;
                                        s.preview(cx)
                                    },
                                )),
                            )
                            .child(
                                self.pill("gold", self.tr("Gold", "طلایی"), self.style.yellow, cx)
                                    .small()
                                    .when(compact, |b| b.px(px(10.)))
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.style.yellow = true;
                                        s.preview(cx)
                                    })),
                            ),
                    )
                    .child(self.placement(compact, cx))
            })
    }

    fn transcript(&self, cx: &Context<Self>) -> Div {
        let mut list = v_flex()
            .id("transcript")
            .track_scroll(&self.transcript_scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_2()
            .pr_2();
        for (i, cue) in self.cues.iter().enumerate() {
            let (line, h) = &self.lines[i];
            let active = self.selected == Some(i);
            let time = cue.start;
            list = list.child(
                v_flex()
                    .id(("cue", i))
                    .flex_none()
                    .p_3()
                    .rounded_lg()
                    .gap_1()
                    .border_1()
                    .border_color(rgb(if active { 0x9483e2 } else { EDGE }))
                    .bg(rgb(if active { 0x292942 } else { CANVAS }))
                    .cursor_pointer()
                    .hover(|v| v.bg(rgb(0x2d344b)))
                    .on_click(cx.listener(move |s, _, _, cx| s.seek(time, cx)))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .font_family("Segoe UI")
                                    .text_size(px(13. * self.scale()))
                                    .text_color(rgb(if active { LILAC } else { SOFT }))
                                    .child(self.number(&format!(
                                        "{}  –  {}",
                                        clock(time),
                                        clock(cue.end)
                                    ))),
                            )
                            .child(
                                self.button(("edit", i), self.tr("Edit", "ویرایش"), false)
                                    .ghost()
                                    .small()
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |s, _, window, cx| {
                                        cx.stop_propagation();
                                        s.edit(i, window, cx)
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .when(cue.text.is_empty(), |v| {
                                v.child(self.text(self.tr("Hidden", "پنهان"), 14., SOFT, 100.))
                            })
                            .when(!cue.text.is_empty(), |v| {
                                v.child(
                                    img(line.clone())
                                        .w(px(360.))
                                        .max_w_full()
                                        .h(px(*h))
                                        .object_fit(ObjectFit::Contain),
                                )
                            }),
                    ),
            );
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(self.text(self.tr("Transcript", "زیرنویس‌ها"), 20., INK, 180.))
                    .child(
                        div()
                            .text_color(rgb(SOFT))
                            .child(self.number(&self.cues.len().to_string())),
                    )
                    .child(div().flex_1())
                    .child(
                        self.button("srt", self.tr("Save SRT", "ذخیرهٔ SRT"), false)
                            .small()
                            .outline()
                            .disabled(self.busy)
                            .on_click(cx.listener(|s, _, w, cx| s.save(true, w, cx))),
                    ),
            )
            .child(list)
    }

    fn font_button(&self, cx: &Context<Self>) -> Button {
        self.button("font", &self.prefs.font, false)
            .icon(IconName::ALargeSmall)
            .small()
            .disabled(self.busy)
            .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Fonts, w, cx)))
    }

    fn controls(&self, window: &Window, cx: &Context<Self>) -> Div {
        let loaded = self.video.is_some();
        let ready = !self.cues.is_empty();
        let mut languages = h_flex()
            .gap_2()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        for (index, (id, en, fa)) in LANGUAGES.iter().enumerate() {
            languages = languages.child(
                self.pill(id, self.tr(en, fa), self.language == index, cx)
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.language = index;
                        cx.notify()
                    })),
            );
        }
        let missing = self.db.needed(&self.prefs, LANGUAGES[self.language].0);
        let needs_tools = loaded && !self.db.ready("video");
        let size = amount(missing.iter().map(|id| size_of(id)).sum());
        let action = if !loaded {
            self.tr("Open video", "باز کردن ویدیو").to_string()
        } else if needs_tools {
            self.tr("Get video tools", "دریافت ابزار ویدیو").into()
        } else if !missing.is_empty() {
            format!(
                "{}  •  {size}",
                self.tr("Download & generate", "دانلود و ساخت زیرنویس")
            )
        } else if ready {
            self.tr("Regenerate", "ساخت دوباره").into()
        } else {
            self.tr("Generate captions", "ساخت زیرنویس").into()
        };
        let intro = if loaded {
            self.tr(
                "Choose the language you hear in the video.",
                "زبان گفتار ویدیو را انتخاب کنید.",
            )
        } else {
            self.tr("Open a video or drop it here. Review the Farsi captions as it plays, then export a vertical MP4.","ویدیو را باز کنید یا اینجا رها کنید. زیرنویس فارسی را هنگام پخش بررسی کنید و خروجی عمودی بگیرید.")
        };
        let body = v_flex()
            .bg(rgb(PANEL))
            .flex_1()
            .min_w_0()
            .py_3()
            .px_4()
            .justify_center()
            .gap_3();

        let compact = f32::from(window.viewport_size().height)
            < (if ready { 610. } else { 485. }) * self.scale();
        let body = if ready && compact {
            let toggle = self
                .button(
                    "toggle-setup",
                    if self.show_setup {
                        self.tr("Transcript", "زیرنویس‌ها")
                    } else {
                        self.tr("Settings", "تنظیمات")
                    },
                    false,
                )
                .small()
                .icon(if self.show_setup {
                    IconName::ArrowLeft
                } else {
                    IconName::Settings2
                })
                .disabled(self.busy)
                .on_click(cx.listener(|s, _, _, cx| {
                    s.show_setup = !s.show_setup;
                    cx.notify();
                }));
            if !self.show_setup {
                return body
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .when(self.prefs.fa, |v| v.flex_row_reverse())
                            .child(self.font_button(cx))
                            .child(toggle),
                    )
                    .child(self.transcript(cx));
            }
            body.child(toggle)
        } else {
            body
        };
        body.child(
            v_flex()
                .gap_3()
                .when(self.prefs.fa, |v| v.items_end())
                .when(!ready && !compact, |v| {
                    v.child(div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        if loaded {
                            self.tr("Generate Farsi captions", "ساخت زیرنویس فارسی")
                        } else {
                            self.tr("Caption your Short", "زیرنویس ویدیوهای کوتاه")
                        },
                        27.,
                        INK,
                        440.,
                    )))
                    .child(self.text(intro, 15., SOFT, 420.))
                })
                .child(self.text(self.tr("Spoken language", "زبان گفتار"), 14., INK, 220.))
                .child(languages)
                .child(
                    h_flex()
                        .gap_2()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
                        .child(self.font_button(cx))
                        .child(
                            self.button("change-model", self.tr("Models", "مدل‌ها"), false)
                                .small()
                                .ghost()
                                .icon(IconName::Settings2)
                                .disabled(self.busy)
                                .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Models, w, cx))),
                        ),
                ),
        )
        .child(
            self.button("go", &action, !ready)
                .when(!ready, |b| b.large())
                .loading(self.busy && !ready)
                .disabled(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !loaded {
                        s.browse(w, cx)
                    } else if needs_tools {
                        s.switch(Tab::Tools, w, cx)
                    } else {
                        s.generate(cx)
                    }
                })),
        )
        .when(!loaded && !compact, |v| {
            v.child(self.text(
                self.tr(
                    "MP4, MOV, MKV, WebM and more",
                    "پشتیبانی از MP4، MOV، MKV و WebM",
                ),
                14.,
                SOFT,
                425.,
            ))
        })
        .when(ready && !compact, |v| v.child(self.transcript(cx)))
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let mut foot = h_flex()
            .flex_none()
            .min_h(px(48.))
            .py_2()
            .px_6()
            .gap_3()
            .border_t_1()
            .border_color(rgb(EDGE))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                div()
                    .size_2()
                    .rounded_full()
                    .flex_none()
                    .bg(rgb(if self.error {
                        0xff9d94
                    } else if self.busy {
                        LILAC
                    } else {
                        MINT
                    })),
            );
        if let Some((progress, total)) = &self.progress {
            let done = progress.done.load(Ordering::Relaxed);
            let cancel = progress.clone();
            foot = foot
                .child(self.text(&self.status, 14., SOFT, 245.))
                .child(
                    div().flex_1().h(px(5.)).rounded_full().bg(rgb(EDGE)).child(
                        div()
                            .h_full()
                            .rounded_full()
                            .bg(rgb(MINT))
                            .w(relative((done as f32 / *total as f32).min(1.))),
                    ),
                )
                .child(self.number(&format!("{} / {}", amount(done), amount(*total))))
                .child(
                    self.button("cancel", self.tr("Cancel", "لغو"), false)
                        .small()
                        .on_click(move |_, _, _| cancel.cancel.store(true, Ordering::Relaxed)),
                );
        } else {
            foot = foot
                .child(self.text(
                    &self.status,
                    14.,
                    if self.error { 0xffb4a8 } else { SOFT },
                    730.,
                ))
                .when_some(self.output.clone(), |v, p| {
                    v.child(
                        self.button("show", self.tr("Show in folder", "نمایش در پوشه"), false)
                            .small()
                            .on_click(move |_, _, cx| cx.reveal_path(&p)),
                    )
                });
        }
        foot.child(div().flex_1()).child(self.zoom_controls(cx))
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        v_flex()
            .id("studio")
            .track_focus(&self.focus)
            .size_full()
            .bg(rgb(CANVAS))
            .text_color(rgb(INK))
            .font_family("Segoe UI")
            .text_size(px(15. * self.scale()))
            .on_drop(cx.listener(|s, files: &ExternalPaths, _, cx| {
                if let Some(file) = files.paths().first() {
                    s.open(file.clone(), cx)
                }
            }))
            .capture_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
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
            .child(self.title_bar())
            .child(self.header(cx))
            .child(if self.tab == Tab::Studio {
                div()
                    .flex()
                    .flex_row()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .flex_1()
                    .min_h_0()
                    .child(self.screen(window, cx))
                    .child(if let Some((index, input)) = &self.draft {
                        self.editing(*index, input.clone(), cx)
                    } else {
                        self.controls(window, cx)
                    })
            } else {
                self.downloads(
                    f32::from(window.viewport_size().height) < 545. * self.scale(),
                    cx,
                )
            })
            .child(self.footer(cx))
    }
}
