use super::*;
use image::{Frame, GrayImage, Rgba, RgbaImage};
use std::sync::LazyLock;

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
    let pixels = RgbaImage::from_fn(320, 96, |x, y| {
        let alpha = SHEET.get_pixel(i % 7 * 320 + x, i / 7 * 96 + y)[0];
        Rgba([INK as u8, (INK >> 8) as u8, (INK >> 16) as u8, alpha])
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
        self.status(self.tr("Preparing local files…", "آماده‌سازی فایل‌ها…"));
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
                        s.status(s.tr("Download complete", "دانلود کامل شد"));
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
                        s.status(s.tr("Download cancelled", "دانلود لغو شد"))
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
                self.status(self.tr("Download removed", "فایل‌های دانلودشده حذف شدند"));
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
        self.installed_only = false;
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    fn pack_info(&self, id: &'static str) -> (&'static str, &'static str, bool) {
        match id {
            "small" => (
                "Whisper Small",
                self.tr(
                    "Speech • Multilingual, balanced CPU usage",
                    "تشخیص گفتار چندزبانه با مصرف متعادل پردازنده",
                ),
                true,
            ),
            "base" => (
                "Whisper Base",
                self.tr(
                    "Speech • Faster on low-memory PCs",
                    "تشخیص گفتار سریع‌تر برای رایانه‌های ضعیف‌تر",
                ),
                false,
            ),
            "persian" => (
                "Whisper Turbo Persian",
                self.tr(
                    "Farsi speech • Specialized transcription",
                    "تشخیص گفتار تخصصی فارسی",
                ),
                true,
            ),
            "madlad" => (
                "MADLAD-400 3B",
                self.tr(
                    "Translation • Direct to Farsi, higher memory use",
                    "ترجمهٔ مستقیم به فارسی با مصرف حافظهٔ بیشتر",
                ),
                true,
            ),
            "argos" => (
                "Argos EN → FA",
                self.tr(
                    "Translation • Lightweight, via English",
                    "ترجمهٔ کم‌حجم با واسطهٔ انگلیسی",
                ),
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
                    self.tr(
                        "Included • Also used for the interface",
                        "همراه برنامه • قلم رابط کاربری",
                    )
                } else if fallback {
                    self.tr(
                        "Words containing چ use Noto Sans Arabic",
                        "واژه‌هایی با حرف چ با قلم نوتو نمایش داده می‌شوند",
                    )
                } else {
                    self.tr(
                        "Google Fonts • Persian captions",
                        "قلم گوگل برای زیرنویس فارسی",
                    )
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
            .or_insert_with(|| (font_preview(id), 160., 48.));
        img(image.clone())
            .w(px(*w))
            .h(px(*h))
            .object_fit(ObjectFit::Contain)
            .into_any_element()
    }

    fn pack_row(&self, id: &'static str, cx: &Context<Self>) -> Div {
        let (name, desc, recommended) = self.pack_info(id);
        let ready = self.db.ready(id);
        let chosen = ready && self.selected_pack(id);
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
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.number(name)),
            )
            .when(recommended, |v| {
                v.child(
                    div()
                        .border_1()
                        .rounded_md()
                        .px_2()
                        .border_color(rgb(0x554c80))
                        .child(self.text(self.tr("Recommended", "پیشنهادی"), 12., LILAC, 135.)),
                )
            });
        let mut actions = h_flex().gap_2();
        if ready {
            if chosen {
                actions = actions.child(
                    h_flex()
                        .gap_1()
                        .text_color(rgb(MINT))
                        .child(Icon::new(IconName::Check).small())
                        .child(self.text(
                            if TOOLS.contains(&id) {
                                self.tr("Installed", "نصب شده")
                            } else {
                                self.tr("Selected", "انتخاب شده")
                            },
                            14.,
                            MINT,
                            115.,
                        )),
                );
            } else {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("select-{id}")),
                        self.tr("Select", "انتخاب"),
                        false,
                    )
                    .disabled(self.busy)
                    .on_click(cx.listener(move |s, _, _, cx| s.choose(id, cx))),
                );
            }
            if id != NOTO && !system {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("remove-{id}")),
                        self.tr("Remove", "حذف"),
                        false,
                    )
                    .ghost()
                    .small()
                    .disabled(self.busy)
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
                    )
                    .ghost()
                    .small()
                    .disabled(self.busy)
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
                )
                .icon(IconName::ArrowDown)
                .disabled(self.busy)
                .on_click(
                    cx.listener(move |s, _, _, cx| s.install(vec![id.into()], None, false, cx)),
                ),
            );
        }
        h_flex()
            .flex_none()
            .gap(px(15.))
            .px(px(18.))
            .py_3()
            .border_b_1()
            .border_color(rgb(EDGE))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .when(self.prefs.fa, |v| v.items_end())
                    .child(title)
                    .child(self.text(desc, 14., SOFT, 440.)),
            )
            .when(self.tab == Tab::Fonts, |v| v.child(self.font_sample(id)))
            .child(self.text(&size, 13., SOFT, 100.))
            .child(actions)
    }

    pub fn downloads(&self, compact: bool, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut ids: Vec<&'static str> = match self.tab {
            Tab::Fonts => FONTS.iter().map(|f| f.name.as_str()).collect(),
            Tab::Models => MODELS.to_vec(),
            _ => TOOLS.to_vec(),
        };
        if self.tab == Tab::Fonts {
            ids.sort_by_key(|id| !self.pack_info(id).2);
        }
        ids.retain(|&id| {
            (!self.installed_only || self.db.ready(id))
                && (self.pack_info(id).0.to_lowercase().contains(&query)
                    || self.pack_info(id).1.to_lowercase().contains(&query))
        });
        let mut list = v_flex()
            .id("packs")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .rounded_lg()
            .border_1()
            .border_color(rgb(EDGE))
            .bg(rgb(PANEL));
        if ids.is_empty() {
            list = list.child(div().p_5().child(self.text(
                self.tr("No matches", "نتیجه‌ای پیدا نشد"),
                15.,
                SOFT,
                400.,
            )))
        }
        for id in ids {
            list = list.child(self.pack_row(id, cx));
        }
        let help = match self.tab {
            Tab::Models => self.tr(
                "Choose a speech model and a translator. Farsi speech skips translation.",
                "یک مدل گفتار و یک مترجم انتخاب کنید. گفتار فارسی نیازی به ترجمه ندارد.",
            ),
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
                self.pill(id, label, self.tab == tab, cx)
                    .on_click(cx.listener(move |s, _, w, cx| s.switch(tab, w, cx))),
            );
        }
        let mut panel = v_flex().flex_1().min_h_0().gap_3().px_5().py_3();
        let mut filters = h_flex()
            .gap_3()
            .when(self.prefs.fa, |v| v.flex_row_reverse());
        if compact {
            filters = filters.child(tabs);
        } else {
            panel = panel.child(tabs).child(
                h_flex()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(help, 15., SOFT, 820.)),
            );
        }
        panel.child(filters
                .child(Icon::new(IconName::Search))
                .when(!compact,|v|v.child(self.text(self.tr("Search","جستجو"),14.,SOFT,90.)))
                .child(div().flex_1().min_w_0().child(Input::new(&self.search).cleanable(true)))
                .child(self.pill("installed",self.tr("Installed only","فقط نصب‌شده‌ها"),self.installed_only,cx)
                    .on_click(cx.listener(|s,_,_,cx|{s.installed_only = !s.installed_only;cx.notify()}))))
            .child(list)
            .when(self.tab==Tab::Models, |v| v.child(h_flex().gap_3().when(self.prefs.fa, |v|v.flex_row_reverse())
                .child(self.pill("special",self.tr("Persian specialist","مدل تخصصی فارسی"),self.prefs.specialist,cx)
                    .disabled(self.busy).on_click(cx.listener(|s,_,_,cx|{s.prefs.specialist = !s.prefs.specialist;s.persist();cx.notify()})))
                .child(self.text(self.tr("Used for Farsi. Auto-detect uses it when installed.","برای گفتار فارسی استفاده می‌شود. در حالت خودکار باید از قبل نصب شده باشد."),14.,SOFT,620.))))
    }
}
