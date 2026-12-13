use super::*;
use image::{Frame, GrayImage, Rgba, RgbaImage};
use std::sync::LazyLock;

const FONT_SOURCE: (&str, &str) = (
    "Google Fonts • Persian captions",
    "قلم گوگل برای زیرنویس فارسی",
);

// The sheet is stored in manifest order, independent of search and recommendation sorting.
// Decode it only when the Fonts tab first needs a sample.
fn font_preview(id: &str) -> Arc<RenderImage> {
    static SHEET: LazyLock<GrayImage> = LazyLock::new(|| {
        image::load_from_memory(include_bytes!("../assets/font-samples.png"))
            .expect("embedded font gallery")
            .into_luma8()
    });
    let i = FONTS
        .iter()
        .position(|f| f.name == id)
        .expect("catalog font") as u32;
    let ink = colors().ink;
    let pixels = RgbaImage::from_fn(320, 96, |x, y| {
        let alpha = SHEET.get_pixel(i % 7 * 320 + x, i / 7 * 96 + y)[0];
        Rgba([ink as u8, (ink >> 8) as u8, (ink >> 16) as u8, alpha])
    });
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

#[::core::prelude::v1::test]
fn offline_samples_match_the_font_manifest() {
    use sha2::{Digest, Sha256};
    let mut order = Sha256::new();
    for font in FONTS.iter() {
        order.update(&font.file.sha);
        let image = font_preview(&font.name);
        let ink = image
            .as_bytes(0)
            .unwrap()
            .chunks_exact(4)
            .filter(|p| p[3] > 80)
            .count();
        assert!(ink > 100, "Missing preview for {}", font.name);
    }
    assert_eq!(
        format!("{:x}", order.finalize()),
        "7ecc7574362702d40d50cf0bfbf9e7f46b21f085d0cb049ac149fffcf9d9644e",
        "Regenerate the sheet with cargo run --release --example font_samples after catalog changes"
    );
}

impl Studio {
    pub(super) fn start_progress(&mut self, total: u64, cx: &mut Context<Self>) -> Arc<Progress> {
        let progress = Arc::new(Progress::default());
        self.progress = Some((progress.clone(), total));
        self.busy = true;
        let signal = progress.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(160))
                    .await;
                let ongoing = this
                    .update(cx, |s, cx| {
                        let active = s
                            .progress
                            .as_ref()
                            .is_some_and(|(p, _)| Arc::ptr_eq(p, &progress));
                        if active {
                            cx.notify();
                        }
                        active
                    })
                    .unwrap_or(false);
                if !ongoing {
                    break;
                }
            }
        })
        .detach();
        signal
    }

    pub fn install(
        &mut self,
        ids: Vec<String>,
        existing: Option<PathBuf>,
        generate: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.stop();
        let total = ids.iter().map(|id| size_of(id)).sum();
        let signal = self.start_progress(total, cx);
        self.status(Status("Preparing local files…", "آماده‌سازی فایل‌ها…"));
        let db = self.db.clone();
        let packages = ids.clone();
        let task = cx.background_executor().spawn(async move {
            for id in packages {
                db.install(&id, existing.as_deref(), &signal)?;
            }
            anyhow::Ok(())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.busy = false;
                s.progress = None;
                match result {
                    Ok(()) => {
                        s.status(Status("Download complete", "دانلود کامل شد"));
                        if generate {
                            s.generate(cx);
                        } else if ids[0] == "video" {
                            s.tab = Tab::Studio;
                            s.preview(cx);
                        } else if ids[0] != "python" {
                            s.choose(&ids[0], cx);
                        }
                    }
                    Err(e) if e.to_string() == "Cancelled" => {
                        s.status(Status("Download cancelled", "دانلود لغو شد"))
                    }
                    Err(e) => s.fail(e),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        match id {
            "base" | "small" => self.prefs.speech = id.into(),
            "madlad" | "argos" => self.prefs.translation = id.into(),
            "persian" => self.prefs.specialist = true,
            "python" | "video" => return,
            name => {
                self.prefs.font = name.into();
                self.style.font = name.into();
                self.preview(cx);
            }
        }
        self.persist();
        cx.notify();
    }

    fn selected_pack(&self, id: &str) -> bool {
        match id {
            "base" | "small" => self.prefs.speech == id,
            "madlad" | "argos" => self.prefs.translation == id,
            "persian" => self.prefs.specialist,
            "python" | "video" => true,
            _ => self.prefs.font == id,
        }
    }

    fn remove_pack(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.confirm(
            format!(
                "{} {id}?",
                self.tr(
                    "Remove the downloaded files for",
                    "فایل‌های دانلودشده حذف شوند؟"
                )
            ),
            cx,
            move |s, cx| s.remove_confirmed(id, cx),
        );
    }
    fn remove_confirmed(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.db.remove(id) {
            Err(e) => self.fail(e),
            Ok(()) => {
                if self.selected_pack(id) {
                    match id {
                        "base" | "small" => {
                            self.prefs.speech = if id == "base" { "small" } else { "base" }.into()
                        }
                        "madlad" | "argos" => {
                            self.prefs.translation =
                                if id == "madlad" { "argos" } else { "madlad" }.into()
                        }
                        "persian" => self.prefs.specialist = false,
                        "python" | "video" => {}
                        _ => self.choose(NOTO, cx),
                    }
                    self.persist();
                }
                self.status(Status("Download removed", "فایل‌های دانلودشده حذف شدند"));
            }
        }
        cx.notify()
    }

    pub fn switch(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            self.stop();
            self.ready();
        }
        self.tab = tab;
        self.packs_scroll.scroll_to_top_of_item(0);
        self.installed_only = false;
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    pub(super) fn pack_info<'a>(&self, id: &'a str) -> (&'a str, &'static str, bool) {
        match id {
            "small" => (
                "Whisper Small",
                self.tr(
                    "Multilingual, balanced CPU use",
                    "چندزبانه با مصرف متعادل پردازنده",
                ),
                false,
            ),
            "base" => (
                "Whisper Base",
                self.tr("Faster on low-memory PCs", "سریع‌تر برای رایانه‌های کم‌حافظه"),
                false,
            ),
            "persian" => (
                "Whisper Turbo Persian",
                self.tr("Specialized for Farsi speech", "ویژهٔ گفتار فارسی"),
                false,
            ),
            "madlad" => (
                "MADLAD-400 3B",
                self.tr(
                    "Direct to Farsi, higher memory use",
                    "مستقیم به فارسی با مصرف حافظهٔ بیشتر",
                ),
                false,
            ),
            "argos" => (
                "Argos EN → FA",
                self.tr("Smaller download, via English", "کم‌حجم با واسطهٔ انگلیسی"),
                false,
            ),
            "python" => (
                "CTranslate2",
                self.tr(
                    "Required for speech and translation • Includes Python",
                    "موتور تشخیص گفتار و ترجمه همراه با پایتون",
                ),
                false,
            ),
            "video" => (
                "FFmpeg",
                self.tr(
                    "Required for playback and video export",
                    "برای پخش و خروجی ویدیو",
                ),
                false,
            ),
            name => {
                let fallback = FONTS.iter().any(|f| f.name == name && f.fallback);
                let desc = if name == NOTO {
                    self.tr("Interface font", "قلم رابط کاربری")
                } else if fallback {
                    self.tr(
                        "Words containing چ use Noto Sans Arabic",
                        "واژه‌هایی با حرف چ با قلم نوتو نمایش داده می‌شوند",
                    )
                } else {
                    self.tr(FONT_SOURCE.0, FONT_SOURCE.1)
                };
                (
                    name,
                    desc,
                    matches!(name, NOTO | "Vazirmatn" | "Noto Naskh Arabic"),
                )
            }
        }
    }

    fn font_sample(&self, id: &str) -> AnyElement {
        let mut labels = self.labels.borrow_mut();
        let (image, w, h) = labels
            .entry((id.to_owned(), 0, 0, 0))
            .or_insert_with(|| (font_preview(id), 176., 52.8));
        img(image.clone())
            .flex_none()
            .w(px(*w * self.scale()))
            .h(px(*h * self.scale()))
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    }

    fn pack_row(&self, id: &'static str, for_setup: bool, cx: &Context<Self>) -> Div {
        let (name, desc, recommended_font) = self.pack_info(id);
        let ready = self.db.ready(id);
        let chosen = ready && self.selected_pack(id);
        let font_row = self.tab == Tab::Fonts;
        let palette = colors();
        let scale = self.scale();
        let system = id == "video" && ready && !self.db.path(id).join(".complete").exists();
        let size = if system {
            self.tr("System", "سیستم").to_string()
        } else if id == NOTO {
            self.tr("Built in", "داخلی").to_string()
        } else {
            amount(size_of(id))
        };
        let title = h_flex()
            .flex_wrap()
            .gap_1()
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.to_owned()),
            )
            .when(recommended_font || for_setup, |v| {
                let badge = if for_setup {
                    match LANGUAGES[self.language].0 {
                        "fa" => self.tr("For Farsi", "برای فارسی"),
                        "en" => self.tr("For English", "برای انگلیسی"),
                        _ => self.tr("For auto-detect", "برای تشخیص خودکار"),
                    }
                } else {
                    self.tr("Recommended", "پیشنهادی")
                };
                v.child(
                    div()
                        .border_1()
                        .rounded_md()
                        .px_2()
                        .border_color(rgb(palette.text(0x7666a4)))
                        .bg(rgb(palette.surface(0x282441)))
                        .child(self.text(badge, 12., palette.accent, 170.)),
                )
            });
        let mut actions = h_flex()
            .gap_2()
            .flex_none()
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .when(font_row, |v| {
                v.w(px(142. * scale)).flex_wrap().justify_between()
            });
        if ready {
            if chosen {
                let state = if TOOLS.contains(&id) {
                    self.tr("Installed", "نصب شده")
                } else {
                    self.tr("Selected", "انتخاب شده")
                };
                // System tools and the built-in font have no action button to announce them.
                actions = actions.child(
                    self.access.expose(
                        SharedString::from(format!("state-{id}")),
                        accesskit::Role::Label,
                        &format!("{name} • {state} • {size}"),
                        h_flex()
                            .gap_1()
                            .when(self.prefs.fa, |v| v.flex_row_reverse())
                            .text_color(rgb(palette.focus))
                            .child(Icon::new(IconName::Check).small())
                            .child(self.text(state, 14., palette.focus, 115.)),
                    ),
                );
            } else {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("select-{id}")),
                        self.tr("Select", "انتخاب"),
                        false,
                        self.busy,
                    )
                    .describe(name)
                    .on_click(cx.listener(move |s, _, _, cx| s.choose(id, cx))),
                );
            }
            if id != NOTO && !system {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("remove-{id}")),
                        self.tr("Remove", "حذف"),
                        false,
                        self.busy,
                    )
                    .ghost()
                    .small()
                    .describe(name)
                    .on_click(cx.listener(move |s, _, _, cx| s.remove_pack(id, cx))),
                );
            }
        } else {
            if MODELS.contains(&id) {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("local-{id}")),
                        self.tr("Use existing", "فایل محلی"),
                        false,
                        self.busy,
                    )
                    .ghost()
                    .small()
                    .describe(name)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let pick = FileDialog::new()
                            .set_parent(&dialogs::Parent(w))
                            .set_title(id);
                        s.dialog(
                            cx,
                            move || {
                                if id == "argos" {
                                    pick.add_filter("Argos", &["argosmodel", "zip"]).pick_file()
                                } else {
                                    pick.pick_folder()
                                }
                            },
                            move |s, path, cx| {
                                if let Some(path) = path {
                                    s.install(vec![id.into()], Some(path), false, cx);
                                }
                            },
                        );
                    })),
                );
            }
            actions = actions.child(
                self.button(
                    SharedString::from(format!("get-{id}")),
                    self.tr("Download", "دانلود"),
                    false,
                    self.busy,
                )
                .describe(&format!("{name} • {size} • {desc}"))
                .icon(IconName::ArrowDown)
                .on_click(
                    cx.listener(move |s, _, _, cx| s.install(vec![id.into()], None, false, cx)),
                ),
            );
        }
        h_flex()
            .flex_none()
            .gap(px(13.))
            .px(px(18.))
            .py(px(if font_row { 6. * scale } else { 6. }))
            .border_b_1()
            .border_color(rgb(palette.edge))
            .when(font_row && chosen, |v| v.bg(rgb(palette.surface(0x222b3e))))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .when(self.prefs.fa, |v| v.items_end())
                    .child(title)
                    .when(
                        !font_row || desc != self.tr(FONT_SOURCE.0, FONT_SOURCE.1),
                        |v| {
                            v.child(self.text(
                                desc,
                                14.,
                                palette.soft,
                                if font_row && self.prefs.fa {
                                    120. * scale
                                } else {
                                    440.
                                },
                            ))
                        },
                    ),
            )
            .when(font_row, |v| v.child(self.font_sample(id)))
            .child(
                h_flex()
                    .flex_none()
                    .when(font_row, |v| v.w(px(58. * scale)))
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(&size, 13., palette.soft, 150.)),
            )
            .child(actions)
    }

    fn download_heading(&self, id: &'static str, heading: &str) -> Div {
        let palette = colors();
        h_flex()
            .flex_none()
            .bg(rgb(palette.canvas))
            .border_b_1()
            .border_color(rgb(palette.edge))
            .px(px(18.))
            .py_1()
            .font_weight(FontWeight::SEMIBOLD)
            .when(self.prefs.fa, |v| v.justify_end())
            .child(self.access.expose(
                id,
                accesskit::Role::Heading,
                heading,
                self.text(heading, 15., palette.ink, 440.),
            ))
    }

    pub(super) fn is_translator(id: &str) -> bool {
        matches!(id, "madlad" | "argos")
    }

    pub fn downloads(&self, compact: bool, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut ids: Vec<&'static str> = match self.tab {
            Tab::Fonts => FONTS.iter().map(|f| f.name.as_str()).collect(),
            Tab::Models => MODELS.to_vec(),
            _ => TOOLS.to_vec(),
        };
        let speech_heading = self.tr("Speech recognition", "تشخیص گفتار");
        let translation_heading = self.tr("Translation to Farsi", "ترجمه به فارسی");
        ids.retain(|&id| {
            let (name, description, _) = self.pack_info(id);
            let heading = if Self::is_translator(id) {
                translation_heading
            } else {
                speech_heading
            };
            (!self.installed_only || self.db.ready(id))
                && (name.to_lowercase().contains(&query)
                    || description.to_lowercase().contains(&query)
                    || (self.tab == Tab::Models && heading.to_lowercase().contains(&query)))
        });
        let mut list = v_flex()
            .id("packs")
            .track_scroll(&self.packs_scroll)
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .rounded_lg()
            .border_1()
            .border_color(rgb(colors().edge))
            .bg(rgb(colors().panel));
        if ids.is_empty() {
            list = list.child(
                h_flex()
                    .p_5()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(
                        if self.installed_only {
                            self.tr(
                                "Turn off Installed only to see all matches.",
                                "برای دیدن همهٔ نتایج، «فقط نصب‌شده‌ها» را خاموش کنید.",
                            )
                        } else {
                            self.tr(
                                "No matches. Try a different search.",
                                "نتیجه‌ای پیدا نشد. عبارت دیگری جستجو کنید.",
                            )
                        },
                        15.,
                        colors().soft,
                        650.,
                    )),
            )
        }
        let lang = LANGUAGES[self.language].0;
        let pack = |index, id, for_setup| view::ScrollRow {
            index,
            scroll: self.packs_scroll.clone(),
            row: self
                .pack_row(id, for_setup, cx)
                .id(SharedString::from(format!("pack-{id}"))),
        };
        if self.tab == Tab::Fonts {
            let (mut installed, mut available): (Vec<_>, Vec<_>) =
                ids.into_iter().partition(|id| self.db.ready(id));
            installed.sort_by_key(|id| (!self.selected_pack(id), !self.pack_info(id).2));
            available.sort_by_key(|id| !self.pack_info(id).2);
            let mut index = 0;
            for (rows, id, heading) in [
                (
                    installed,
                    "installed-fonts",
                    self.tr("Installed fonts", "قلم‌های نصب‌شده"),
                ),
                (
                    available,
                    "available-fonts",
                    self.tr("Available fonts", "قلم‌های قابل دانلود"),
                ),
            ] {
                if rows.is_empty() {
                    continue;
                }
                list = list.child(self.download_heading(id, heading));
                index += 1;
                for id in rows {
                    list = list.child(pack(index, id, false));
                    index += 1;
                }
            }
        } else if self.tab == Tab::Models {
            let mut index = 0;
            let packages = self.prefs.caption_packages(lang);
            let (translation, speech): (Vec<_>, Vec<_>) =
                ids.into_iter().partition(|id| Self::is_translator(id));
            for (mut rows, id, heading) in [
                (speech, "speech-models", speech_heading),
                (translation, "translators", translation_heading),
            ] {
                if rows.is_empty() {
                    continue;
                }
                rows.sort_by_key(|id| !packages.contains(id));
                list = list.child(self.download_heading(id, heading));
                index += 1; // Section heading
                for id in rows {
                    list = list.child(pack(index, id, packages.contains(&id)));
                    index += 1;
                }
            }
        } else {
            for (index, id) in ids.into_iter().enumerate() {
                list = list.child(pack(index, id, false));
            }
        }
        let help = match self.tab {
            Tab::Models => match lang {
                "fa" => self.tr(
                    "Farsi speech needs only a speech model. You can skip translators.",
                    "برای گفتار فارسی فقط مدل گفتار لازم است و نیازی به مترجم ندارید.",
                ),
                "en" => self.tr(
                    "English speech needs a speech model and a translator.",
                    "برای گفتار انگلیسی یک مدل گفتار و یک مترجم لازم است.",
                ),
                _ => self.tr(
                    "Auto-detect needs a speech model and a translator. For Farsi audio, select Farsi in the editor.",
                    "تشخیص خودکار به مدل گفتار و مترجم نیاز دارد. برای گفتار فارسی، در ویرایشگر «فارسی» را انتخاب کنید.",
                ),
            },
            Tab::Fonts => self.tr(
                "Choose a caption font. Preview and export use the same font.",
                "قلم زیرنویس را انتخاب کنید. پیش‌نمایش و خروجی از همین قلم استفاده می‌کنند.",
            ),
            _ => self.tr(
                "Tools run locally. Installed video tools on your PC are reused.",
                "ابزارها روی رایانه اجرا می‌شوند. ابزارهای ویدیویی نصب‌شده دوباره دانلود نمی‌شوند.",
            ),
        };
        let mut tabs = h_flex()
            .gap_2()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        for (id, tab, label) in [
            ("models", Tab::Models, self.tr("Models", "مدل‌ها")),
            ("fonts", Tab::Fonts, self.tr("Fonts", "قلم‌ها")),
            ("tools", Tab::Tools, self.tr("Tools", "ابزارها")),
        ] {
            tabs = tabs.child(
                self.pill(id, label, self.tab == tab, false, cx)
                    .on_click(cx.listener(move |s, _, w, cx| s.switch(tab, w, cx))),
            );
        }
        let mut panel = v_flex()
            .flex_1()
            .min_h_0()
            .gap(px(12.))
            .px(px(16.))
            .py(px(14.));
        let mut filters = h_flex()
            .gap_3()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        if compact {
            filters = filters.child(tabs);
        } else {
            panel = panel.child(tabs).child(
                h_flex()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(help, 15., colors().soft, 820.)),
            );
        }
        let filters = filters
            .child(Icon::new(IconName::Search))
            .when(!compact, |v| {
                v.child(self.text(self.tr("Search", "جستجو"), 14., colors().soft, 90.))
            })
            .child(
                div().flex_1().min_w_0().child(
                    self.access
                        .expose(
                            "search",
                            accesskit::Role::SearchInput,
                            self.tr("Search downloads", "جستجوی دانلودها"),
                            Input::new(&self.search).cleanable(true),
                        )
                        .search(self.search.clone(), cx),
                ),
            )
            .child(
                self.pill(
                    "installed",
                    self.tr("Installed only", "فقط نصب‌شده‌ها"),
                    self.installed_only,
                    false,
                    cx,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.installed_only = !s.installed_only;
                    s.packs_scroll.scroll_to_top_of_item(0);
                    cx.notify();
                })),
            );
        panel
            .child(filters)
            .child(view::scroll_area(list, &self.packs_scroll))
            .when(self.tab == Tab::Models, |v| {
                let specialist = self
                    .pill(
                        "special",
                        self.tr("Persian specialist", "مدل تخصصی فارسی"),
                        self.prefs.specialist,
                        self.busy,
                        cx,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.prefs.specialist = !s.prefs.specialist;
                        s.persist();
                        cx.notify();
                    }));
                v.child(h_flex().gap_3().when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(specialist)
                    .child(self.text(self.tr(
                        "Used for Farsi. Auto-detect uses it when installed.",
                        "برای گفتار فارسی استفاده می‌شود. در حالت خودکار باید از قبل نصب شده باشد."
                    ), 14., colors().soft, 620.)))
            })
    }
}
