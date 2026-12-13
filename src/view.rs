use super::*;

pub(super) struct CachedLine {
    image: Arc<RenderImage>,
    height: f32,
    used: bool,
}

const PREVIEW_SHARE: f32 = 0.44;

// Shape at bounded widths so resizing does not rerasterize every cue on every pixel.
fn transcript_width(window_width: f32) -> u32 {
    let available = window_width * (1. - PREVIEW_SHARE) - 72.;
    (available as u32 / 48 * 48).clamp(48, 720)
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

    pub(super) fn refresh_line(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.remove(&index) {
            release_image(line.image, cx);
        }
        self.transcript_scroll
            .splice_focusable(index..index + 1, [Some(self.row_focus[index].clone())]);
    }

    pub(super) fn refresh_lines(&mut self, cx: &mut Context<Self>) {
        for (_, line) in self.lines.drain() {
            release_image(line.image, cx);
        }
        self.row_focus
            .resize_with(self.cues.len(), || cx.focus_handle().tab_stop(false));
        let scroll = &self.transcript_scroll;
        let top = scroll.logical_scroll_top();
        scroll.splice_focusable(
            0..scroll.item_count(),
            self.row_focus.iter().cloned().map(Some),
        );
        if top.item_ix < self.cues.len() {
            scroll.scroll_to(ListOffset {
                item_ix: top.item_ix,
                offset_in_item: px(0.),
            });
        }
    }

    pub(super) fn reveal_cue(&self, i: usize) {
        let scroll = &self.transcript_scroll;
        // Unmeasured rows have no pixel offset yet. Anchor to the logical
        // item when jumping to a distant cue or changing the wrap width.
        if scroll.bounds_for_item(i).is_some() {
            scroll.scroll_to_reveal_item(i);
        } else {
            scroll.scroll_to(ListOffset {
                item_ix: i,
                offset_in_item: px(0.),
            });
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
        if let Some(i) = self.selected {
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
        let rtl = text.chars().any(|c| ('\u{0600}'..='\u{06ff}').contains(&c));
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
        let color = if disabled {
            colors().text(0x909fb8)
        } else {
            ink
        };
        let button = self
            .control(id)
            .named(text)
            .disabled(disabled)
            .when(disabled, |b| b.text_color(rgb(color)))
            .when(self.prefs.zoom >= 120, |b| b.compact());
        if text.chars().any(|c| ('\u{600}'..='\u{6ff}').contains(&c)) {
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
                .focus(|s| s.border_color(rgb(colors().on_primary)))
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
        let ink = if on {
            colors().on_selected
        } else {
            colors().soft
        };
        self.labeled(id, label, ink, disabled).checked(on).custom(
            ButtonCustomVariant::new(cx)
                .color(
                    rgb(if on {
                        colors().selected
                    } else {
                        colors().canvas
                    })
                    .into(),
                )
                .foreground(rgb(ink).into())
                .border(
                    rgb(if on {
                        colors().text(0x9483e2)
                    } else {
                        colors().track
                    })
                    .into(),
                )
                .hover(
                    rgb(if on && colors().contrast {
                        colors().selected
                    } else {
                        colors().surface(0x343953)
                    })
                    .into(),
                )
                .active(
                    rgb(if on && colors().contrast {
                        colors().selected
                    } else {
                        colors().surface(0x484270)
                    })
                    .into(),
                ),
        )
    }

    fn back_icon(&self) -> IconName {
        if self.prefs.fa {
            IconName::ArrowRight
        } else {
            IconName::ArrowLeft
        }
    }

    fn title_bar(&self) -> gpui_component::TitleBar {
        let mut logo = h_flex().gap(px(3.)).items_center().mr_1();
        for h in [11., 21., 30., 17., 24., 12.] {
            logo = logo.child(
                div()
                    .w(px(4.))
                    .h(px(h))
                    .rounded_full()
                    .bg(rgb(colors().accent)),
            );
        }
        gpui_component::TitleBar::new()
            .h(px((38. * self.scale()).max(36.)))
            .bg(rgb(colors().canvas))
            .border_color(rgb(colors().edge))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .child(logo)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        self.tr("Motarjem", "مترجم"),
                        16.,
                        colors().ink,
                        180.,
                    )))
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
            .px(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgb(colors().edge))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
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
                self.button("lang", self.tr("فارسی", "English"), false, self.busy)
                    .ghost()
                    .icon(IconName::Globe)
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.prefs.fa = !s.prefs.fa;
                        s.persist();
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
                    self.busy,
                )
                .icon(if studio {
                    IconName::Settings2
                } else {
                    self.back_icon()
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.switch(if studio { Tab::Models } else { Tab::Studio }, w, cx)
                })),
            )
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

    pub(super) fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_drag(cx);
        self.expanded = !self.expanded;
        if !self.expanded
            && let Some((_, input)) = &self.draft
        {
            window.focus(&input.read(cx).focus);
        } else {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    fn picture(&self, loaded: bool, needs_tools: bool, height: f32, cx: &Context<Self>) -> Div {
        let width = height * 9. / 16.;
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded_xl()
            .bg(rgb(colors().surface(0x080c15)))
            .flex()
            .items_center()
            .justify_center();
        if !loaded {
            screen = screen.child(img(self.poster.clone()).size_full());
        } else if let Some(frame) = self.frame.clone() {
            screen = screen.child(img(frame).size_full());
        } else {
            let msg = if needs_tools
                || !(self.loading || self.source == Source::Checking || self.playing.is_some())
            {
                self.tr("Preview unavailable", "پیش‌نمایش در دسترس نیست")
            } else {
                self.tr("Loading…", "در حال بارگذاری…")
            };
            screen = screen.child(self.text(msg, 14., colors().soft, (width - 10.).max(1.)));
        }
        if needs_tools {
            screen
        } else {
            self.caption_canvas(screen, width, height, cx)
        }
    }

    fn screen(&self, window: &Window, needs_tools: bool, cx: &Context<Self>) -> Div {
        let loaded = self.video.is_some() && (!needs_tools || !self.cues.is_empty());
        let compact = loaded
            && !self.expanded
            && f32::from(window.viewport_size().height) < 560. + 155. * self.scale();
        // Fit the frame to the space left after layout, including wrapped status messages.
        // The image and its drag target share the same 9:16 bounds.
        let studio = cx.entity();
        let picture = canvas(
            move |bounds, window, cx| {
                let height =
                    f32::from(bounds.size.height).min(f32::from(bounds.size.width) * 16. / 9.);
                let size = size(px(height * 9. / 16.), px(height));
                let mut frame = studio.update(cx, |s, cx| {
                    #[cfg(test)]
                    {
                        s.preview_size = size;
                    }
                    s.picture(loaded, needs_tools, height, cx)
                        .into_any_element()
                });
                frame.prepaint_as_root(
                    bounds.center() - point(size.width / 2., size.height / 2.),
                    size.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                frame
            },
            |_, mut frame, window, cx| frame.paint(window, cx),
        )
        .flex_1()
        .min_w_0()
        .h_full();
        let side = compact && self.show_style;
        let padding = if compact { 10. } else { 16. };
        let player_width = (300. * self.scale()).clamp(384., 480.);
        let narrow = !self.expanded
            && f32::from(window.viewport_size().width) * PREVIEW_SHARE - 2. * padding < 440.;
        let player = v_flex()
            .flex_none()
            .w(px(player_width))
            .max_w_full()
            .gap(px(6.))
            .when(self.expanded, |v| {
                v.child(
                    self.button(
                        "restore-preview",
                        self.tr("Back to editor", "بازگشت به ویرایشگر"),
                        false,
                        false,
                    )
                    .icon(IconName::Minimize)
                    .tab_stop(true)
                    .tooltip("Esc")
                    .mb(px(16.))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_preview(w, cx))),
                )
            })
            .when(loaded, |v| v.child(self.playback(narrow, cx)))
            .when(loaded && self.show_style && !side, |v| {
                v.child(self.inspector(false, cx))
            });
        let stage = h_flex()
            .flex_1()
            .w_full()
            .min_h_0()
            .gap(px(14.))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(picture)
            .when(side, |v| v.child(self.inspector(true, cx)));
        if self.expanded {
            return h_flex()
                .flex_1()
                .p(px(16.))
                .gap(px(24.))
                .when(self.prefs.fa, |v| v.flex_row_reverse())
                .justify_center()
                .child(
                    stage
                        .h_full()
                        .max_w(window.viewport_size().height * (9. / 16.)),
                )
                .child(player);
        }
        v_flex()
            .w(relative(PREVIEW_SHARE))
            .flex_none()
            .items_center()
            .p(px(padding))
            .gap(px(if compact { 6. } else { 10. }))
            .child(stage)
            .when(!loaded, |v| {
                v.child(self.text(
                    self.tr("Sample video • 9:16", "نمونهٔ ویدیو • ۹:۱۶"),
                    14.,
                    colors().soft,
                    340.,
                ))
            })
            .when(loaded, |v| v.child(player))
    }

    pub(super) fn click_cue(
        &mut self,
        i: usize,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            self.edit(i, window, cx);
        } else {
            self.seek(self.cues[i].start, cx);
        }
    }

    fn cue_row(&mut self, i: usize, cx: &Context<Self>) -> AnyElement {
        let cue = &self.cues[i];
        let scale = self.scale();
        let cached = self.lines.entry(i).or_insert_with(|| {
            let (image, height) =
                self.typesetter
                    .borrow_mut()
                    .line(&cue.text, scale, self.line_width);
            CachedLine {
                image,
                height,
                used: true,
            }
        });
        cached.used = true;
        let (line, h) = (cached.image.clone(), cached.height);
        let active = self.selected == Some(i);
        let (outline, stroke) = colors().cue_border(active);
        let time = cue.start;
        let edit = self.tr("Edit caption", "ویرایش زیرنویس");
        // Keep the action mounted for Tab and UI Automation, with no layout
        // shift as the pointer or playhead moves between rows.
        let pencil = self
            .control(("edit", i))
            .tooltip(edit)
            .describe(&format!("{} • {}", self.number(&clock(time)), cue.text))
            .icon(
                Icon::default()
                    .path("pencil.svg")
                    .text_color(rgb(colors().ink)),
            )
            .small()
            .custom(
                ButtonCustomVariant::new(cx)
                    .hover(rgb(colors().surface(0x484270)).into())
                    .active(rgb(colors().surface(0x514780)).into()),
            )
            .when(!active, |b| {
                b.opacity(0.)
                    .group_hover("cue-row", |v| v.opacity(1.))
                    .focus(|v| v.opacity(1.).border_color(rgb(colors().focus)))
            })
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, window, cx| {
                cx.stop_propagation();
                s.edit(i, window, cx);
            }));
        div()
            .pb(px(8.))
            .pr(px(16.))
            .w_full()
            .child(
                v_flex()
                    .id(("cue", i))
                    .group("cue-row")
                    .track_focus(&self.row_focus[i])
                    .flex_none()
                    // Keep row measurements stable as playback moves the thicker outline.
                    .px(px(13. - stroke))
                    .py(px(9. - stroke))
                    .rounded_lg()
                    .gap(px(2.))
                    .border(px(stroke))
                    .border_color(rgb(outline))
                    .bg(rgb(if active {
                        colors().surface(0x292942)
                    } else {
                        colors().canvas
                    }))
                    .cursor_pointer()
                    .hover(|v| v.bg(rgb(colors().surface(0x2d344b))))
                    .on_click(cx.listener(move |s, event: &ClickEvent, window, cx| {
                        s.click_cue(i, event.click_count(), window, cx);
                    }))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13. * self.scale()))
                                    .text_color(rgb(if active {
                                        colors().accent
                                    } else {
                                        colors().soft
                                    }))
                                    .child(self.number(&format!(
                                        "{}  –  {}",
                                        clock(time),
                                        clock(cue.end)
                                    ))),
                            )
                            .child(pencil),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .when(cue.text.is_empty(), |v| {
                                v.child(self.text(
                                    self.tr("Hidden", "پنهان"),
                                    14.,
                                    colors().soft,
                                    100.,
                                ))
                            })
                            .when(!cue.text.is_empty(), |v| {
                                v.child(
                                    img(line)
                                        .w(px(self.line_width as f32))
                                        .max_w_full()
                                        .h(px(h))
                                        .object_fit(ObjectFit::Contain),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn transcript(&self, toggle: accessibility::Control, cx: &Context<Self>) -> Div {
        let studio = cx.entity();
        let list = list(self.transcript_scroll.clone(), move |i, _, cx| {
            studio.update(cx, |s, cx| s.cue_row(i, cx))
        })
        .flex_1()
        .min_h_0()
        .w_full();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(self.text(self.tr("Captions", "زیرنویس‌ها"), 17., colors().ink, 180.))
                    .child(
                        div()
                            .text_color(rgb(colors().soft))
                            .child(self.number(&self.cues.len().to_string())),
                    )
                    .child(div().flex_1())
                    .child(toggle)
                    .child(
                        self.button("srt", self.tr("Save SRT", "ذخیرهٔ SRT"), false, self.busy)
                            .small()
                            .outline()
                            .tooltip(self.tr(
                                "Save only the caption text and timing in a separate file.",
                                "ذخیرهٔ متن و زمان نمایش زیرنویس‌ها در فایلی جداگانه",
                            ))
                            .on_click(cx.listener(|s, _, w, cx| s.save(true, w, cx))),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&self.transcript_scroll),
            )
    }

    fn font_button(&self, cx: &Context<Self>) -> accessibility::Control {
        self.button("font", &self.prefs.font, false, self.busy)
            .icon(IconName::ALargeSmall)
            .small()
            .ghost()
            .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Fonts, w, cx)))
    }

    fn inline_size(&self, size: &str) -> String {
        if self.prefs.fa {
            format!("\u{2066}{size}\u{2069}")
        } else {
            size.to_owned()
        }
    }

    fn download_list(&self, missing: &[String]) -> Div {
        let mut list = v_flex()
            .gap_2()
            .border_t_1()
            .border_color(rgb(colors().edge))
            .pt_2();
        for id in missing {
            let (name, _, _) = self.pack_info(id);
            let role = match id.as_str() {
                "python" => self.tr("Caption tool", "ابزار زیرنویس"),
                _ if Self::is_translator(id) => self.tr("Translation", "ترجمه"),
                _ => self.tr("Speech to text", "گفتار به متن"),
            };
            let size = amount(size_of(id));
            let label = format!("{name} • {role} • {}", self.number(&size));
            list = list.child(
                self.access.expose(
                    ElementId::Name(format!("setup-package-{id}").into()),
                    accesskit::Role::Label,
                    &label,
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
                        .child(
                            div()
                                .text_size(px(14. * self.scale()))
                                .child(name.to_owned()),
                        )
                        .child(self.text(role, 14., colors().soft, 150.))
                        .child(div().flex_1())
                        .child(self.text(&size, 14., colors().soft, 150.)),
                ),
            );
        }
        list
    }

    fn video_setup(&self, body: Div, cx: &Context<Self>) -> Div {
        let opening = self.video.is_none();
        let (title, intro, action) = if opening {
            (
                self.tr("Add Farsi captions", "ساخت زیرنویس فارسی"),
                self.tr(
                    "Open a video or drop it here. Export a vertical MP4 with captions or save a separate subtitle file (SRT).",
                    "ویدیو را باز کنید یا اینجا رها کنید. ویدیوی عمودی با زیرنویس (MP4) یا فایل جداگانهٔ زیرنویس (SRT) ذخیره کنید.",
                ),
                self.tr("Open video", "باز کردن ویدیو").to_owned(),
            )
        } else {
            (
                self.tr("Set up video playback", "راه‌اندازی پخش ویدیو"),
                self.tr(
                    "Download FFmpeg to preview your video and export it with captions.",
                    "برای پیش‌نمایش و ذخیرهٔ ویدیو با زیرنویس، FFmpeg را دانلود کنید.",
                ),
                format!(
                    "{}  •  {}",
                    self.tr("Download FFmpeg", "دانلود FFmpeg"),
                    self.inline_size(&amount(size_of("video"))),
                ),
            )
        };
        body.child(
            v_flex()
                .gap_3()
                .when(self.prefs.fa, |v| v.items_end())
                .child(self.access.expose(
                    "video-setup-title",
                    accesskit::Role::Heading,
                    title,
                    div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        title,
                        25.,
                        colors().ink,
                        465.,
                    )),
                ))
                .child(self.access.expose(
                    "video-setup-intro",
                    accesskit::Role::Label,
                    intro,
                    self.text(intro, 15., colors().soft, 440.),
                )),
        )
        .child(
            self.button("go", &action, true, self.busy)
                .large()
                .loading(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if opening {
                        s.browse(w, cx)
                    } else {
                        s.install(vec!["video".into()], None, false, cx)
                    }
                })),
        )
        .when(opening, |v| {
            v.child(
                h_flex()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(
                        self.tr(
                            "MP4, MOV, MKV, WebM and more",
                            "پشتیبانی از MP4، MOV، MKV و WebM",
                        ),
                        14.,
                        colors().soft,
                        450.,
                    )),
            )
        })
    }

    fn controls(&self, window: &Window, needs_tools: bool, cx: &Context<Self>) -> Div {
        let body = v_flex()
            .bg(rgb(colors().panel))
            .flex_1()
            .min_w_0()
            .py(px(14.))
            .px(px(16.))
            .justify_center()
            .gap_3();
        if self.video.is_none() || (needs_tools && self.cues.is_empty()) {
            return self.video_setup(body, cx);
        }
        if self.cues.is_empty() && self.source != Source::WithAudio {
            let message = match self.source {
                Source::VideoOnly => self.tr(
                    "Choose a video with speech to generate captions.",
                    "برای ساخت زیرنویس، ویدیویی انتخاب کنید که در آن صحبت می‌شود.",
                ),
                Source::Unreadable => self.tr(
                    "Can’t open this video. Check that it plays on this PC.",
                    "ویدیو باز نشد. بررسی کنید که روی این رایانه پخش می‌شود.",
                ),
                _ => self.tr("Checking video…", "در حال بررسی ویدیو…"),
            };
            return body
                .child(self.access.expose(
                    "video-check",
                    accesskit::Role::Label,
                    message,
                    self.text(message, 18., colors().ink, 440.),
                ))
                .when(
                    matches!(self.source, Source::VideoOnly | Source::Unreadable),
                    |v| {
                        v.child(
                            self.button(
                                "choose-another",
                                self.tr("Choose another video", "انتخاب ویدیوی دیگر"),
                                true,
                                self.busy,
                            )
                            .large()
                            .on_click(cx.listener(|s, _, w, cx| s.browse(w, cx))),
                        )
                    },
                );
        }
        let ready = !self.cues.is_empty();
        let transcript_toggle = if ready {
            let toggle = self
                .button(
                    "toggle-setup",
                    if self.show_setup {
                        self.tr("Captions", "زیرنویس‌ها")
                    } else {
                        self.tr("Settings", "تنظیمات")
                    },
                    false,
                    self.busy,
                )
                .small()
                .icon(if self.show_setup {
                    self.back_icon()
                } else {
                    IconName::Settings2
                })
                .on_click(cx.listener(|s, _, _, cx| {
                    s.show_setup = !s.show_setup;
                    cx.notify();
                }));
            if !self.show_setup {
                return body.child(self.transcript(toggle, cx));
            }
            Some(toggle)
        } else {
            None
        };
        let mut languages = h_flex()
            .gap_2()
            .flex_wrap()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        for (index, (id, en, fa)) in LANGUAGES.iter().enumerate() {
            languages = languages.child(
                self.pill(id, self.tr(en, fa), self.language == index, self.busy, cx)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.language = index;
                        cx.notify()
                    })),
            );
        }
        let lang = LANGUAGES[self.language].0;
        let speech = self.prefs.speech_for(lang);
        let translator = self.prefs.translator_for(lang);
        let compact = f32::from(window.viewport_size().height) < 500. * self.scale();
        let mut presets = h_flex()
            .gap_2()
            .when(compact, |v| v.gap_1())
            .flex_wrap()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        for preset in catalog::presets(lang) {
            let selected =
                speech == preset.speech && preset.translation.is_none_or(|id| id == translator);
            presets = presets.child(
                self.pill(
                    preset.key,
                    preset.label[self.prefs.fa as usize],
                    selected,
                    self.busy,
                    cx,
                )
                .when(compact, |b| b.small())
                .tooltip(match preset.key {
                    "light" if preset.speech == "vosk" => self.tr(
                        "Smallest download. Captions won’t include punctuation.",
                        "کم‌حجم‌ترین گزینه است. زیرنویس‌ها نشانه‌گذاری ندارند.",
                    ),
                    "light" => self.tr(
                        "Smallest download for this language.",
                        "کم‌حجم‌ترین گزینه برای این زبان است.",
                    ),
                    "balanced" => self.tr(
                        "A balance between download size and caption quality.",
                        "تعادل بین حجم دانلود و کیفیت زیرنویس",
                    ),
                    _ => self.tr(
                        "Prioritize caption quality with a larger download.",
                        "برای کیفیت بالاتر، فایل‌های بزرگ‌تری دانلود می‌شوند.",
                    ),
                })
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.prefs.select_model(preset.speech, lang);
                    if let Some(id) = preset.translation {
                        s.prefs.select_model(id, lang);
                    }
                    s.persist();
                    cx.notify();
                })),
            );
        }
        let selection = if lang == "fa" {
            self.pack_info(speech).0.to_owned()
        } else {
            format!(
                "{}  •  {}",
                self.pack_info(speech).0,
                self.pack_info(translator).0
            )
        };
        let missing = self.db.needed(&self.prefs, lang);
        let size = amount(missing.iter().map(|id| size_of(id)).sum());
        let action = if needs_tools {
            self.tr("Open Tools", "رفتن به ابزارها").into()
        } else if !missing.is_empty() {
            format!(
                "{}  •  {}",
                self.tr("Download & generate", "دانلود و ساخت زیرنویس"),
                self.inline_size(&size)
            )
        } else if ready {
            self.tr("Generate captions again", "ساخت دوبارهٔ زیرنویس")
                .into()
        } else {
            self.tr("Generate captions", "ساخت زیرنویس").into()
        };
        let hint = if lang == "en" {
            self.tr(
                "Motarjem translates English speech into Farsi captions.",
                "مترجم برای گفتار انگلیسی زیرنویس فارسی می‌سازد.",
            )
            .to_owned()
        } else if lang == "fa" {
            if speech == "vosk" {
                self.tr(
                    "This model creates Farsi captions without punctuation.",
                    "این مدل زیرنویس فارسی را بدون علائم نگارشی می‌سازد.",
                )
            } else {
                self.tr(
                    "No translation needed for Farsi speech.",
                    "برای گفتار فارسی نیازی به ترجمه نیست.",
                )
            }
            .to_owned()
        } else if let Some(translator) = missing.iter().find(|id| Self::is_translator(id)) {
            let size = amount(size_of(translator));
            if self.prefs.fa {
                // Keep the size in the same script as the surrounding, wrapping label.
                let size = self
                    .number(&size)
                    .replace('.', "٫")
                    .replace(" GB", " گیگابایتی")
                    .replace(" MB", " مگابایتی")
                    .replace(" KB", " کیلوبایتی");
                format!(
                    "برای گفتار فارسی، «فارسی» را انتخاب کنید تا ابزار ترجمهٔ {size} دانلود نشود."
                )
            } else {
                let size = size.replace(' ', "\u{a0}");
                format!("For Farsi speech, choose Farsi to skip the {size} translator download.")
            }
        } else {
            self.tr(
                "Motarjem detects the language and creates Farsi captions.",
                "مترجم زبان گفتار را تشخیص می‌دهد و زیرنویس فارسی می‌سازد.",
            )
            .to_owned()
        };

        let title = self.tr("Spoken language", "زبان گفتار");
        let mut rows = Vec::new();
        if let Some(toggle) = transcript_toggle {
            rows.push(("setup-transcript", v_flex().child(toggle)));
        }
        rows.push((
            "setup-language",
            v_flex()
                .gap_2()
                .when(self.prefs.fa, |v| v.items_end())
                .child(self.access.expose(
                    "setup-language-label",
                    accesskit::Role::Heading,
                    title,
                    div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                        title,
                        if compact { 20. } else { 25. },
                        colors().ink,
                        440.,
                    )),
                ))
                .child(languages)
                .child(self.access.expose(
                    "setup-language-hint",
                    accesskit::Role::Label,
                    &hint,
                    self.text(&hint, 14., colors().soft, 560.),
                )),
        ));
        rows.push((
            "setup-models",
            v_flex()
                .gap_2()
                .when(self.prefs.fa, |v| v.items_end())
                .child(presets)
                .child(
                    self.access.expose(
                        "setup-model-selection",
                        accesskit::Role::Label,
                        &selection,
                        // Model names keep their original digits in both languages.
                        div()
                            .text_size(px(14. * self.scale()))
                            .text_color(rgb(colors().soft))
                            .max_w(px(560.))
                            .child(selection.clone()),
                    ),
                ),
        ));
        rows.push((
            "setup-action",
            v_flex().child(
                self.button("go", &action, !ready, self.busy)
                    .when(!ready, |b| b.large())
                    .loading(self.busy && !ready)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if needs_tools {
                            s.switch(Tab::Tools, w, cx)
                        } else {
                            s.generate(cx)
                        }
                    })),
            ),
        ));
        if !needs_tools && !missing.is_empty() {
            let details = if self.show_download_details {
                self.tr("Hide download details", "پنهان کردن جزئیات دانلود")
            } else {
                self.tr("Show download details", "نمایش جزئیات دانلود")
            };
            rows.push((
                "setup-download-summary",
                h_flex().when(self.prefs.fa, |v| v.justify_end()).child(
                    self.button("setup-download-toggle", details, false, false)
                        .small()
                        .ghost()
                        .icon(if self.show_download_details {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .checked(self.show_download_details)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.show_download_details = !s.show_download_details;
                            cx.notify();
                        })),
                ),
            ));
            if self.show_download_details {
                rows.push(("setup-download-packages", self.download_list(&missing)));
            }
        }
        rows.push((
            "setup-options",
            h_flex()
                .gap_2()
                .flex_wrap()
                .border_t_1()
                .border_color(rgb(colors().edge))
                .pt_2()
                .when(self.prefs.fa, |v| v.flex_row_reverse())
                .child(self.font_button(cx))
                .child(
                    self.button("change-model", self.tr("Models", "مدل‌ها"), false, self.busy)
                        .small()
                        .ghost()
                        .icon(IconName::Settings2)
                        .on_click(cx.listener(|s, _, w, cx| s.switch(Tab::Models, w, cx))),
                ),
        ));
        let last = rows.len() - 1;
        let setup = v_flex()
            .id("caption-setup")
            .track_scroll(&self.setup_scroll)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .px_4()
            .py(px(if compact { 12. } else { 24. }))
            .children(rows.into_iter().enumerate().map(|(index, (id, row))| {
                ScrollRow {
                    index,
                    scroll: self.setup_scroll.clone(),
                    row: row
                        .id(id)
                        .flex_none()
                        .w_full()
                        .max_w(px(560. * self.scale()))
                        .mx_auto()
                        .when(index != last, |v| v.mb(px(if compact { 8. } else { 16. })))
                        .when(index == 0, |v| v.mt(auto()))
                        .when(index == last, |v| v.mb(auto())),
                }
            }));
        scroll_area(setup, &self.setup_scroll)
            .min_w_0()
            .bg(rgb(colors().panel))
    }

    fn footer(&self, cx: &Context<Self>) -> Div {
        let mut foot = h_flex()
            .flex_none()
            .min_h(px(48.))
            .py_2()
            .px(px(16.))
            .gap(px(12.))
            .border_t_1()
            .border_color(rgb(colors().edge))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                div()
                    .size_2()
                    .rounded_full()
                    .flex_none()
                    .bg(rgb(if self.error {
                        colors().text(0xff9d94)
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
                                    div()
                                        .h_full()
                                        .rounded_full()
                                        .bg(rgb(if colors().contrast {
                                            colors().primary
                                        } else {
                                            colors().focus
                                        }))
                                        .w(relative(
                                            done.min(*total) as f32 / (*total).max(1) as f32,
                                        )),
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
                        colors().text(0xffb4a8)
                    } else if self.expanded && self.caption_warning().is_some() {
                        colors().text(0xffd28a)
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
        titlebar::install(window, (38. * self.scale()).max(36.));
        if window.focused(cx).is_none() {
            window.focus(&self.focus);
        }
        let width = transcript_width(window.viewport_size().width.into());
        if width != self.line_width && self.tab == Tab::Studio && !self.expanded {
            self.line_width = width;
            self.refresh_lines(cx);
            if let Some(i) = self.selected {
                self.reveal_cue(i);
            }
        }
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
                if s.expanded && e.keystroke.key == "escape" {
                    s.toggle_preview(w, cx);
                    cx.stop_propagation();
                    return;
                }
                if !s.expanded && s.edit_shortcut(e, cx) {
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
                if s.tab == Tab::Studio
                    && s.draft.is_none()
                    && !s.busy
                    && s.duration > 0
                    && e.keystroke.modifiers == Modifiers::default()
                {
                    let focused = s.seek_focus.is_focused(w);
                    let time = match e.keystroke.key.as_str() {
                        "left" | "down" if focused => Some(s.position.saturating_sub(1000)),
                        "right" | "up" if focused => Some(s.position.saturating_add(1000)),
                        "home" if focused => Some(0),
                        "end" if focused => Some(s.duration),
                        "pageup" => s
                            .cues
                            .iter()
                            .rev()
                            .find(|c| c.start < s.position)
                            .map(|c| c.start),
                        "pagedown" => s
                            .cues
                            .iter()
                            .find(|c| c.start > s.position)
                            .map(|c| c.start),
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
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| s.drag_move(e, cx)))
            .capture_any_mouse_up(cx.listener(|s, e: &MouseUpEvent, _, cx| {
                if e.button == MouseButton::Left {
                    s.end_drag(e.position, cx)
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|s, e: &MouseUpEvent, _, cx| s.end_drag(e.position, cx)),
            )
            .child(self.title_bar())
            .when(!self.expanded, |v| v.child(self.header(cx)))
            .child(if self.tab == Tab::Studio {
                let needs_tools = self.video.is_some() && !self.db.ready("video");
                div()
                    .flex()
                    .flex_row()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .flex_1()
                    .min_h_0()
                    .child(self.screen(window, needs_tools, cx))
                    .when(!self.expanded, |v| {
                        v.child(if let Some((index, input)) = &self.draft {
                            self.editing(*index, input.clone(), cx)
                        } else {
                            self.controls(window, needs_tools, cx)
                        })
                    })
            } else {
                self.downloads(
                    f32::from(window.viewport_size().height) < 545. * self.scale(),
                    cx,
                )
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
