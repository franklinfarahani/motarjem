use super::{ScrollRow, scroll_area};
use crate::studio::{LANGUAGES, Source, Studio, Tab, windows::palette::colors};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{IconName, Sizable, button::ButtonVariants, h_flex, v_flex};
use motarjem::{
    catalog,
    library::{amount, size_of},
};

impl Studio {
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
                "caption" => self.tr("Caption tool", "ابزار زیرنویس"),
                "video" => self.tr("Audio decoding", "رمزگشایی صدا"),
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

    pub(super) fn video_setup(&self, window: &Window, cx: &Context<Self>) -> Div {
        if self.video.is_none() {
            return self.video_drop_zone(cx);
        }

        let title = self.tr("Set up video playback", "راه‌اندازی پخش ویدیو");
        let intro = self.tr(
            "Download FFmpeg to preview your video and export it with captions.",
            "برای پیش‌نمایش و ذخیرهٔ ویدیو با زیرنویس، FFmpeg را دانلود کنید.",
        );
        let scale = self.scale();
        let palette = colors();
        let compact = f32::from(window.viewport_size().height) < 520. * scale;
        let width = 480. * scale;
        let header = v_flex()
            .gap(px(4. * scale))
            .when(self.prefs.fa, |v| v.items_end())
            .child(self.access.expose(
                "video-setup-title",
                accesskit::Role::Heading,
                title,
                div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                    title,
                    19.,
                    palette.ink,
                    width,
                )),
            ))
            .child(self.access.expose(
                "video-setup-intro",
                accesskit::Role::Label,
                intro,
                self.text(intro, 14., palette.soft, width),
            ));
        let action = format!(
            "{}  •  {}",
            self.tr("Download FFmpeg", "دانلود FFmpeg"),
            self.inline_size(&amount(size_of("video"))),
        );
        let download = self
            .button("go", &action, true, self.busy)
            .large()
            .h(px(42. * scale))
            .loading(self.busy)
            .on_click(cx.listener(|s, _, _, cx| s.install(s.db.plan_package("video"), None, cx)));
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .px(px(20.))
            .child(
                v_flex()
                    .w(px(536. * scale))
                    .max_w_full()
                    .p(px(if compact { 16. } else { 26. * scale }))
                    .gap(px(if compact { 10. } else { 22. * scale }))
                    .rounded(px(14. * scale))
                    .bg(rgb(palette.panel))
                    .border_1()
                    .border_color(rgb(palette.edge))
                    .child(header)
                    .child(download),
            )
    }

    fn video_drop_zone(&self, cx: &Context<Self>) -> Div {
        let scale = self.scale();
        let palette = colors();
        let title = self.tr("Add Farsi captions", "ساخت زیرنویس فارسی");
        let prompt = self.tr(
            "Drag and drop a video here to get started.",
            "برای شروع، ویدیو را اینجا بکشید و رها کنید.",
        );
        let formats = "MP4, MOV, MKV, WebM, M4V, AVI, MTS";
        let icon = h_flex()
            .size(px(42. * scale))
            .justify_center()
            .rounded(px(11. * scale))
            .bg(rgb(palette.secondary))
            .when(!self.busy, |v| {
                v.group_hover("open-video", move |v| v.bg(rgb(palette.hover)))
            })
            .child(
                svg()
                    .path("upload.svg")
                    .size(px(21. * scale))
                    .text_color(rgb(palette.ink)),
            );
        let instructions = v_flex()
            .items_center()
            .gap(px(5. * scale))
            .child(self.access.expose(
                "video-setup-title",
                accesskit::Role::Heading,
                title,
                div().font_weight(FontWeight::SEMIBOLD).child(self.text(
                    title,
                    19.,
                    palette.ink,
                    460. * scale,
                )),
            ))
            .child(self.access.expose(
                "drop-prompt",
                accesskit::Role::Label,
                prompt,
                self.text(prompt, 15., palette.soft, 460. * scale),
            ));
        let open = self
            .button(
                "go",
                self.tr("Open video", "باز کردن ویدیو"),
                true,
                self.busy,
            )
            .h(px(36. * scale))
            .px(px(18. * scale))
            .on_click(cx.listener(|s, _, w, cx| {
                cx.stop_propagation();
                s.browse(w, cx);
            }));
        let content = v_flex()
            .id("video-drop-zone")
            .group("open-video")
            .items_center()
            .gap(px(16. * scale))
            .px(px(24. * scale))
            .when(!self.busy, |v| {
                v.cursor_pointer()
                    .on_click(cx.listener(|s, _, w, cx| s.browse(w, cx)))
            })
            .child(icon)
            .child(instructions)
            .child(open)
            .child(
                self.access.expose(
                    "video-formats",
                    accesskit::Role::Label,
                    formats,
                    div()
                        .text_size(px(13. * scale))
                        .text_color(rgb(palette.soft))
                        .child(formats),
                ),
            );

        // The root handles file drops. Highlight the workspace without moving its contents.
        v_flex()
            .flex_1()
            .min_h_0()
            .items_center()
            .justify_center()
            .m(px(12.))
            .rounded(px(10.))
            .border_2()
            .border_dashed()
            .border_color(transparent_black())
            .when(!self.busy, |v| {
                v.group("video-workspace")
                    .drag_over::<ExternalPaths>(move |v, _, _, _| {
                        v.bg(rgb(palette.selected)).border_color(rgb(palette.focus))
                    })
            })
            .child(content)
    }

    pub(super) fn controls(
        &self,
        window: &Window,
        needs_tools: bool,
        width: f32,
        cx: &Context<Self>,
    ) -> Div {
        let body = v_flex()
            .bg(rgb(colors().panel))
            .flex_1()
            .min_w_0()
            .py(px(14.))
            .px(px(16.))
            .justify_center()
            .gap_3();
        let ready = !self.cues.is_empty();
        let narrow = width - 32. < 340. * self.scale();
        // Bound the number of cached Persian labels while resizing the center pane.
        let label_width = (((width - 32.) / 32.).floor() * 32.).clamp(32., 560.);
        if !ready && self.source != Source::WithAudio {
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
                            .when(!narrow, |b| b.large())
                            .on_click(cx.listener(|s, _, w, cx| s.browse(w, cx))),
                        )
                    },
                );
        }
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
        let download_plan = self.db.plan_caption(&self.prefs, lang);
        let missing = &download_plan.packages;
        let mut separate_size = None;
        let action = if needs_tools {
            self.tr("Open Tools", "رفتن به ابزارها").into()
        } else if !missing.is_empty() {
            let size = amount(download_plan.total_bytes);
            let label = self.tr("Download & generate", "دانلود و ساخت زیرنویس");
            if narrow {
                separate_size = Some(size);
                label.to_owned()
            } else {
                format!("{label}  •  {}", self.inline_size(&size))
            }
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
                    self.text(&hint, 14., colors().soft, label_width),
                )),
        ));
        rows.push((
            "setup-models",
            v_flex()
                .gap_2()
                .when(self.prefs.fa, |v| v.items_end())
                .child(presets)
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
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
                        )
                        .when(lang != "fa", |v| v.children(self.tone_badge(translator))),
                ),
        ));
        rows.push((
            "setup-action",
            v_flex()
                .gap(px(6.))
                .when_some(separate_size, |v, size| {
                    let label = format!(
                        "{} • {}",
                        self.tr("Download size", "حجم دانلود"),
                        self.inline_size(&size)
                    );
                    v.child(
                        self.access.expose(
                            "setup-size",
                            accesskit::Role::Label,
                            &label,
                            h_flex()
                                .when(self.prefs.fa, |v| v.justify_end())
                                .child(self.text(&label, 14., colors().soft, label_width)),
                        ),
                    )
                })
                .child(
                    self.button("go", &action, !ready, self.busy)
                        .when(!ready && !narrow, |b| b.large().h(px(42. * self.scale())))
                        .when(narrow, |b| b.small().h(px(34. * self.scale())))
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
                rows.push(("setup-download-packages", self.download_list(missing)));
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
            .px(px(16.))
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
}
