use super::{
    LANGUAGES, Status, Studio, Tab, view,
    windows::{accessibility, dialogs, palette::colors},
};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{
    Icon, IconName, Sizable,
    button::{ButtonCustomVariant, ButtonVariants},
    h_flex, v_flex,
};
use image::{Frame, GrayImage, Rgba, RgbaImage};
use motarjem::{
    catalog::{self, MODELS, Role},
    library::{AfterInstall, DownloadPlan, FONTS, NOTO, Progress, TOOLS, amount, size_of},
};
use rfd::FileDialog;
use std::sync::LazyLock;
use std::{path::PathBuf, sync::Arc, time::Duration};

const FONT_SOURCE: (&str, &str) = (
    "Google Fonts • Persian captions",
    "قلم گوگل برای زیرنویس فارسی",
);

// The sheet is stored in manifest order, independent of search and recommendation sorting.
// Decode it only when the Fonts tab first needs a sample.
fn font_preview(id: &str) -> Arc<RenderImage> {
    static SHEET: LazyLock<GrayImage> = LazyLock::new(|| {
        image::load_from_memory(include_bytes!("../../assets/font-samples.png"))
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
        plan: DownloadPlan,
        existing: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.stop();
        let importing = existing.is_some();
        if importing && plan.requires_caption_tool() {
            self.status(Status(
                "First, open Tools and download the caption engine. Then import the model.",
                "اول از بخش «ابزارها» موتور زیرنویس را دانلود کنید. سپس مدل را وارد کنید.",
            ));
            cx.notify();
            return;
        }
        let signal = self.start_progress(plan.total_bytes, cx);
        self.status(if importing {
            Status("Importing model…", "در حال وارد کردن مدل…")
        } else {
            Status("Downloading and installing…", "در حال دانلود و نصب…")
        });
        let db = self.db.clone();
        let task = cx.background_executor().spawn(async move {
            for id in &plan.packages {
                db.install(id, existing.as_deref(), &signal)?;
            }
            anyhow::Ok(plan.after)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.busy = false;
                s.progress = None;
                match result {
                    Ok(after) => {
                        s.status(if importing {
                            Status("Model imported", "مدل وارد شد")
                        } else {
                            Status("Download complete", "دانلود کامل شد")
                        });
                        match after {
                            AfterInstall::Generate => s.generate(cx),
                            AfterInstall::Preview => {
                                s.tab = Tab::Studio;
                                s.preview(cx);
                            }
                            AfterInstall::Choose(id) => s.choose(&id, cx),
                        }
                    }
                    Err(e) if e.to_string() == "Cancelled" => s.status(if importing {
                        Status("Import cancelled", "ورود مدل لغو شد")
                    } else {
                        Status("Download cancelled", "دانلود لغو شد")
                    }),
                    Err(e) => s.fail(
                        e,
                        if importing {
                            Status(
                                "Import failed. Check the model files or download the model.",
                                "مدل وارد نشد. فایل‌ها را بررسی یا مدل را دانلود کنید.",
                            )
                        } else {
                            Status(
                                "Installation failed. Check Details and try again.",
                                "نصب انجام نشد. جزئیات را بررسی و دوباره تلاش کنید.",
                            )
                        },
                    ),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn choose(&mut self, id: &str, cx: &mut Context<Self>) {
        if TOOLS.contains(&id) {
            return;
        }
        if let Some(role) = catalog::role(id) {
            let forced = match role {
                Role::English => Some("en"),
                Role::Persian => Some("fa"),
                _ => None,
            };
            if let Some(lang) = forced {
                self.language = LANGUAGES.iter().position(|l| l.0 == lang).unwrap();
            }
            self.prefs.select_model(id, LANGUAGES[self.language].0);
        } else {
            self.prefs.font = id.into();
            self.preview(cx);
        }
        self.persist();
        cx.notify();
    }

    fn selected_pack(&self, id: &str) -> bool {
        let lang = LANGUAGES[self.language].0;
        match catalog::role(id) {
            Some(Role::Translation) => lang != "fa" && self.prefs.translator_for(lang) == id,
            Some(_) => self.prefs.speech_for(lang) == id,
            None => TOOLS.contains(&id) || self.prefs.font == id,
        }
    }

    fn remove_pack(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let (name, _, _) = self.pack_info(id);
        let prompt = if self.prefs.fa {
            format!("فایل‌های «{name}» از پوشهٔ مترجم حذف شوند؟")
        } else {
            format!("Remove Motarjem’s copy of {name} from this PC?")
        };
        self.confirm(prompt, self.tr("Remove", "حذف"), cx, move |s, cx| {
            s.remove_confirmed(id, cx)
        });
    }
    fn remove_confirmed(&mut self, id: &str, cx: &mut Context<Self>) {
        match self.db.remove(id) {
            Err(e) => self.fail(
                e,
                Status(
                    "Couldn’t remove the files. Check Details and try again.",
                    "فایل‌ها حذف نشدند. جزئیات را بررسی و دوباره تلاش کنید.",
                ),
            ),
            Ok(()) => {
                self.status(Status("Files removed", "فایل‌ها حذف شدند"));
                if catalog::lookup(id).is_some() {
                    self.prefs.forget_model(id);
                    self.persist();
                } else if self.prefs.font == id {
                    self.choose(NOTO, cx);
                }
            }
        }
        cx.notify()
    }

    fn remove_legacy_python(&mut self, cx: &mut Context<Self>) {
        let prompt = if self.prefs.fa {
            "تمام پوشهٔ قدیمی محیط پایتون مترجم از این رایانه حذف شود؟"
        } else {
            "Remove the entire old Motarjem Python runtime folder from this PC?"
        };
        self.confirm(
            prompt,
            self.tr("Remove folder", "حذف پوشه"),
            cx,
            |s, cx| {
                s.busy = true;
                let db = s.db.clone();
                let task = cx
                    .background_executor()
                    .spawn(async move { db.remove_legacy_python() });
                cx.spawn(async move |this, cx| {
                    let result = task.await;
                    this.update(cx, |s, cx| {
                        s.busy = false;
                        match result {
                            Ok(()) => {
                                s.legacy_python = false;
                                s.status(Status(
                                    "Old Python runtime removed",
                                    "محیط قدیمی پایتون حذف شد",
                                ));
                            }
                            Err(e) => s.fail(
                                e,
                                Status(
                                    "Couldn’t remove the old Python runtime. Check Details.",
                                    "محیط قدیمی پایتون حذف نشد. جزئیات را بررسی کنید.",
                                ),
                            ),
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
                cx.notify();
            },
        );
    }

    pub fn switch(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            self.stop();
            self.ready();
        }
        self.tab = tab;
        if self.tab == Tab::Tools {
            // A previous install can contain thousands of files. Check once on
            // entry, off the render thread, then revalidate before removal.
            let db = self.db.clone();
            let task = cx
                .background_executor()
                .spawn(async move { db.has_legacy_python() });
            cx.spawn(async move |this, cx| {
                let found = task.await;
                this.update(cx, |s, cx| {
                    s.legacy_python = found;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        self.packs_scroll.set_offset(Default::default());
        self.installed_only = false;
        if self.search.read(cx).focus.is_focused(window) {
            window.focus(&self.focus);
        }
        self.search.update(cx, |field, cx| field.reset(cx));
        cx.notify();
    }

    pub(super) fn pack_info<'a>(&self, id: &'a str) -> (&'a str, &'static str, bool) {
        if let Some(model) = catalog::lookup(id) {
            return (model.name, model.description[self.prefs.fa as usize], false);
        }
        match id {
            "caption" => (
                "Caption engine",
                self.tr(
                    "Creates and translates captions on this PC.",
                    "برای ساخت و ترجمهٔ زیرنویس روی همین رایانه",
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
                    self.tr("Also used in the app", "قلم برنامه")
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

    fn remove_button(
        &self,
        id: impl Into<ElementId>,
        label: &str,
        cx: &App,
    ) -> accessibility::Control {
        let palette = colors();
        let ink = if self.busy {
            palette.disabled
        } else {
            palette.error
        };
        let tint = Hsla::from(rgb(ink));
        self.control(id)
            .named(label)
            .disabled(self.busy)
            .small()
            .custom(
                ButtonCustomVariant::new(cx)
                    .hover(tint.opacity(0.08))
                    .active(tint.opacity(0.14)),
            )
            .icon(Icon::default().path("trash.svg").text_color(tint))
            .child(self.text(label, 14., ink, 180. * self.scale()))
    }

    fn pack_badge(&self, label: &str, ink: u32) -> Div {
        let palette = colors();
        div()
            .flex_none()
            .border_1()
            .rounded_md()
            .px_2()
            .border_color(rgb(palette.edge))
            .bg(rgb(palette.canvas))
            .child(self.text(label, 12., ink, 170. * self.scale()))
    }

    fn translator_tone(&self, id: &str) -> Option<&'static str> {
        Some(catalog::lookup(id)?.tone?[self.prefs.fa as usize])
    }

    pub(super) fn tone_badge(&self, id: &str) -> Option<accessibility::Accessible> {
        let tone = self.translator_tone(id)?;
        let label = format!("{} • {tone}", self.pack_info(id).0);
        Some(self.access.expose(
            SharedString::from(format!("tone-{id}")),
            accesskit::Role::Label,
            &label,
            self.pack_badge(tone, colors().accent),
        ))
    }

    fn pack_row(
        &self,
        id: &'static str,
        for_setup: bool,
        stacked: bool,
        cx: &Context<Self>,
    ) -> Div {
        let (name, desc, recommended_font) = self.pack_info(id);
        let plan = self.db.plan_package(id);
        let ready = plan.packages.is_empty();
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
            amount(if ready { size_of(id) } else { plan.total_bytes })
        };
        let row = || h_flex().when(self.prefs.fa, |v| v.flex_row_reverse());
        let engine = plan
            .requires_caption_tool()
            .then(|| self.tr("Includes caption engine", "شامل موتور زیرنویس"));
        let title = row()
            .h(px(24. * scale))
            .gap_2()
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
                v.child(self.pack_badge(badge, palette.focus))
            })
            .when_some(engine, |v, text| {
                v.child(self.text(text, 12., palette.soft, 180. * scale))
            });

        // Keep the same two slots even for packages with only one action.
        let first = px(120. * scale);
        let last = px(136. * scale);
        let gap = px(8. * scale);
        let mut actions = row().w(first + gap + last).gap(gap).flex_none();
        if ready {
            let inactive = Self::is_translator(id) && LANGUAGES[self.language].0 == "fa";
            if chosen || inactive {
                let state = if TOOLS.contains(&id) || inactive {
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
                        row()
                            .w(first)
                            .justify_center()
                            .gap_1()
                            .text_color(rgb(palette.focus))
                            .child(Icon::new(IconName::Check).small())
                            .child(self.text(state, 14., palette.focus, 110. * scale)),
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
                    .w(first)
                    .describe(name)
                    .on_click(cx.listener(move |s, _, _, cx| s.choose(id, cx))),
                );
            }
            if id != NOTO && !system {
                actions = actions.child(
                    self.remove_button(
                        SharedString::from(format!("remove-{id}")),
                        self.tr("Remove", "حذف"),
                        cx,
                    )
                    .w(last)
                    .describe(name)
                    .on_click(cx.listener(move |s, _, _, cx| s.remove_pack(id, cx))),
                );
            }
        } else {
            if catalog::lookup(id).is_some() {
                actions = actions.child(
                    self.button(
                        SharedString::from(format!("local-{id}")),
                        if id == "argos" {
                            self.tr("Import file", "انتخاب فایل")
                        } else {
                            self.tr("Import folder", "انتخاب پوشه")
                        },
                        false,
                        self.busy,
                    )
                    .ghost()
                    .small()
                    .w(first)
                    .describe(name)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let pick = FileDialog::new().set_parent(&dialogs::Parent(w)).set_title(
                            match (s.prefs.fa, id == "argos") {
                                (false, true) => format!("Choose the {name} model file"),
                                (false, false) => format!("Choose the folder containing {name}"),
                                (true, true) => format!("فایل مدل «{name}» را انتخاب کنید"),
                                (true, false) => format!("پوشهٔ حاوی مدل «{name}» را انتخاب کنید"),
                            },
                        );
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
                                    s.install(s.db.plan_package(id), Some(path), cx);
                                }
                            },
                        );
                    })),
                );
            } else {
                actions = actions.child(div().w(first));
            }
            actions = actions.child(
                self.button(
                    SharedString::from(format!("get-{id}")),
                    self.tr("Download", "دانلود"),
                    false,
                    self.busy,
                )
                .w(last)
                .describe(&format!("{name} • {size} • {desc}"))
                .when_some(engine, |b, text| b.describe(text))
                .icon(IconName::ArrowDown)
                .on_click(
                    cx.listener(move |s, _, _, cx| s.install(s.db.plan_package(id), None, cx)),
                ),
            );
        }
        let details = v_flex()
            .min_w_0()
            .flex_1()
            .gap_1()
            .when(self.prefs.fa, |v| v.items_end())
            .child(title)
            .when(
                !font_row || desc != self.tr(FONT_SOURCE.0, FONT_SOURCE.1),
                |v| {
                    // The English font fallback note contains one Persian glyph but reads left to right.
                    let description = if self.prefs.fa {
                        self.text(desc, 14., palette.soft, 600. * scale)
                    } else {
                        div()
                            .truncate()
                            .text_size(px((14. * scale).round()))
                            .text_color(rgb(palette.soft))
                            .child(desc)
                            .into_any_element()
                    };
                    v.child(
                        row()
                            .gap_2()
                            .children(self.tone_badge(id))
                            .child(description),
                    )
                },
            );
        let info = row()
            .gap(px(12. * scale))
            .child(details)
            .when(font_row, |v| v.child(self.font_sample(id)));
        let controls = row()
            .h(px(32. * scale))
            .flex_none()
            .gap(px(12. * scale))
            .when(stacked, |v| v.justify_between())
            .child(
                h_flex()
                    .w(px(74. * scale))
                    // Align amounts toward the actions on wide rows and the name on stacked rows.
                    .when(self.prefs.fa == stacked, |v| v.justify_end())
                    .child(self.text(&size, 13., palette.soft, 100. * scale)),
            )
            .child(actions);

        // Switch the whole list at once so no row grows independently of its neighbors.
        let content = if stacked {
            v_flex()
                .justify_center()
                .gap(px(4. * scale))
                .child(info)
                .child(controls)
        } else {
            row()
                .gap(px(12. * scale))
                .child(info.flex_1().min_w_0())
                .child(controls)
        };
        content
            .flex_none()
            .h(px(((if stacked { 100. } else { 64. }) * scale).round()))
            .whitespace_nowrap()
            .px(px(18.))
            .border_b_1()
            .border_color(rgb(palette.edge))
            .when(font_row && chosen, |v| v.bg(rgb(palette.active_row())))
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
        catalog::role(id) == Some(Role::Translation)
    }

    fn search_box(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let field = self.search.read(cx);
        let palette = colors();
        let border = if field.focus.is_focused(window) {
            palette.focus
        } else {
            palette.track
        };
        let scale = self.scale();
        h_flex()
            .flex_1()
            .min_w_0()
            .h(px(32. * scale))
            .rounded_lg()
            .bg(rgb(palette.canvas))
            .border_1()
            .border_color(rgb(border))
            .px(px(8. * scale))
            .gap_1()
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(
                div().flex_1().min_w_0().h_full().child(
                    self.access
                        .expose(
                            "search",
                            accesskit::Role::SearchInput,
                            self.tr("Search downloads", "جستجوی دانلودها"),
                            self.search.clone(),
                        )
                        .shaped_input(self.search.clone(), cx),
                ),
            )
            .when(!field.value().is_empty(), |v| {
                v.child(
                    self.control("clear-search")
                        .ghost()
                        .small()
                        .icon(IconName::CircleX)
                        .tooltip(self.tr("Clear search", "پاک کردن جستجو"))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.search.update(cx, |field, cx| {
                                field.replace_all("", cx);
                                w.focus(&field.focus);
                            });
                        })),
                )
            })
    }

    pub fn downloads(&self, window: &Window, cx: &Context<Self>) -> Div {
        let viewport = window.viewport_size();
        let compact = f32::from(viewport.height) < 545. * self.scale();
        // Allow for the table margins and padding, action columns and longest description.
        let stacked = f32::from(viewport.width) - 70.
            < (if self.tab == Tab::Fonts { 860. } else { 775. }) * self.scale();
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut ids: Vec<&'static str> = match self.tab {
            Tab::Fonts => FONTS.iter().map(|f| f.name.as_str()).collect(),
            Tab::Models => MODELS.iter().map(|model| model.id).collect(),
            _ => TOOLS.to_vec(),
        };
        let speech_heading = self.tr("Speech to text", "گفتار به متن");
        let translation_heading = self.tr("Translation to Farsi", "ترجمه به فارسی");
        ids.retain(|&id| {
            let (name, description, _) = self.pack_info(id);
            let heading = if Self::is_translator(id) {
                translation_heading
            } else {
                speech_heading
            };
            name.to_lowercase().contains(&query)
                || description.to_lowercase().contains(&query)
                || self
                    .translator_tone(id)
                    .is_some_and(|tone| tone.to_lowercase().contains(&query))
                || (self.tab == Tab::Models && heading.to_lowercase().contains(&query))
        });
        let has_matches = !ids.is_empty();
        if self.installed_only {
            ids.retain(|id| self.db.ready(id));
        }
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
        let show_legacy = self.tab == Tab::Tools
            && self.legacy_python
            && ("old python runtime".contains(&query) || "محیط قدیمی پایتون".contains(&query));
        if ids.is_empty() && !show_legacy {
            let message = if !has_matches {
                self.tr(
                    "No matches. Try a different search.",
                    "نتیجه‌ای پیدا نشد. عبارت دیگری جستجو کنید.",
                )
            } else if query.is_empty() {
                self.tr(
                    "Nothing installed here yet. Turn off “Installed only” to see downloads.",
                    "هنوز چیزی در این بخش نصب نشده است. برای دیدن گزینه‌ها، «فقط نصب‌شده‌ها» را خاموش کنید.",
                )
            } else {
                self.tr(
                    "No installed items match. Turn off “Installed only” to see results.",
                    "نتایج جستجو نصب نشده‌اند. برای دیدن آن‌ها، «فقط نصب‌شده‌ها» را خاموش کنید.",
                )
            };
            list = list.child(
                h_flex()
                    .p_5()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(
                        self.access
                            .expose(
                                "empty-downloads",
                                accesskit::Role::Status,
                                message,
                                self.text(message, 15., colors().soft, 650.),
                            )
                            .live(false),
                    ),
            )
        }
        let lang = LANGUAGES[self.language].0;
        let pack = |index, id, for_setup| view::ScrollRow {
            index,
            scroll: self.packs_scroll.clone(),
            row: self
                .pack_row(id, for_setup, stacked, cx)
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
            if show_legacy {
                let prompt = self.tr("Old Python runtime", "محیط قدیمی پایتون");
                list = list.child(
                    h_flex()
                        .flex_none()
                        .min_h(px(64. * self.scale()))
                        .gap_3()
                        .px(px(18.))
                        .justify_between()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
                        .child(self.text(prompt, 14., colors().soft, 600. * self.scale()))
                        .child(
                            self.remove_button(
                                "remove-legacy-python",
                                self.tr("Remove folder", "حذف پوشه"),
                                cx,
                            )
                            .describe(prompt)
                            .on_click(cx.listener(|s, _, _, cx| s.remove_legacy_python(cx))),
                        ),
                );
            }
        }
        let help = match self.tab {
            Tab::Models => match lang {
                "fa" => self.tr(
                    "Choose a model to turn Farsi speech into captions. You can skip the translators.",
                    "برای تبدیل گفتار فارسی به زیرنویس، یک مدل انتخاب کنید. نیازی به ترجمه نیست.",
                ),
                "en" => self.tr(
                    "One model turns English speech into text. A second translates it into Farsi.",
                    "یک مدل گفتار انگلیسی را به متن تبدیل می‌کند و مدل دیگر متن را به فارسی ترجمه می‌کند.",
                ),
                _ => self.tr(
                    "Auto-detect identifies the language. A translator turns speech in other languages into Farsi.",
                    "در حالت تشخیص خودکار، مترجم زبان گفتار را تشخیص می‌دهد و در صورت نیاز آن را به فارسی ترجمه می‌کند.",
                ),
            },
            Tab::Fonts => self.tr(
                "Choose the caption font for the preview and exported video.",
                "قلم زیرنویس را برای پیش‌نمایش و خروجی ویدیو انتخاب کنید.",
            ),
            _ => self.tr(
                "Motarjem runs these tools on your PC and uses FFmpeg if it’s already installed.",
                "این ابزارها روی رایانهٔ شما اجرا می‌شوند. اگر FFmpeg از قبل نصب باشد، مترجم از همان استفاده می‌کند.",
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
            .child(self.search_box(window, cx))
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
                    s.packs_scroll.set_offset(Default::default());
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
                let hint = if self.prefs.specialist {
                    self.tr(
                        "When Auto-detect finds Farsi, it uses your Farsi model if installed.",
                        "اگر مدل فارسی را نصب کرده باشید، مترجم هنگام تشخیص گفتار فارسی از آن استفاده می‌کند.",
                    )
                } else {
                    self.tr(
                        "The multilingual model handles Farsi too.",
                        "برای گفتار فارسی هم از مدل چندزبانه استفاده می‌شود.",
                    )
                };
                v.child(
                    h_flex()
                        .gap_3()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
                        .child(specialist)
                        .child(self.access.expose(
                            "specialist-hint",
                            accesskit::Role::Label,
                            hint,
                            self.text(hint, 14., colors().soft, 620.),
                        )),
                )
            })
    }
}
