use super::{ScrollRow, scroll_area};
use crate::studio::{
    LANGUAGES, Source, Studio, Tab,
    windows::{accessibility, palette::colors},
};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{IconName, Sizable, button::ButtonVariants, h_flex, v_flex};
use motarjem::{
    catalog,
    library::{amount, size_of},
};

impl Studio {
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
        let body = body.px(px(32.));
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
                .h(px(42. * self.scale()))
                .when(opening, |b| b.icon(IconName::FolderOpen))
                .loading(self.busy)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if opening {
                        s.browse(w, cx)
                    } else {
                        s.install(s.db.plan_package("video"), None, cx)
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

    pub(super) fn controls(&self, window: &Window, needs_tools: bool, cx: &Context<Self>) -> Div {
        let body = v_flex()
            .bg(rgb(colors().panel))
            .flex_1()
            .min_w_0()
            .py(px(14.))
            .px(px(16.))
            .justify_center()
            .gap_3();
        let ready = !self.cues.is_empty();
        if self.video.is_none() || (needs_tools && !ready) {
            return self.video_setup(body, cx);
        }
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
                            .large()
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
        let action = if needs_tools {
            self.tr("Open Tools", "رفتن به ابزارها").into()
        } else if !missing.is_empty() {
            let size = amount(download_plan.total_bytes);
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
                    .when(!ready, |b| b.large().h(px(42. * self.scale())))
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
}
