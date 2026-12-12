#![windows_subsystem = "windows"]

mod dialogs;
mod downloads;
mod editor;
mod inspector;
mod persian;
mod titlebar;
mod updates;
mod view;
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{
    Disableable, Icon, IconName, Root, Sizable, Theme, ThemeMode,
    button::*,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use motarjem::{
    library::{FONTS, Library, MODELS, NOTO, Progress, Settings, TOOLS, amount, size_of},
    media::{self, Cue, Style, clock},
    player,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

const CANVAS: u32 = 0x101622;
const PANEL: u32 = 0x192131;
const EDGE: u32 = 0x303c52;
const INK: u32 = 0xf2f5fd;
const SOFT: u32 = 0xa8b6cd;
const LILAC: u32 = 0xc2b3ff;
const MINT: u32 = 0x84e2ce;
const LANGUAGES: [(&str, &str, &str); 3] = [
    ("auto", "Auto-detect", "تشخیص خودکار"),
    ("fa", "Farsi", "فارسی"),
    ("en", "English", "انگلیسی"),
];

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Studio,
    Models,
    Fonts,
    Tools,
}

type LabelCache = HashMap<(String, u32, u32, u32), (Arc<RenderImage>, f32, f32)>;

struct Studio {
    db: Library,
    prefs: Settings,
    tab: Tab,
    focus: FocusHandle,
    search: Entity<InputState>,
    installed_only: bool,
    show_setup: bool,
    progress: Option<(Arc<Progress>, u64)>,
    update: updates::State,
    video: Option<PathBuf>,
    language: usize,
    style: Style,
    cues: Vec<Cue>,
    selected: Option<usize>,
    draft: Option<(usize, Entity<editor::CaptionInput>)>,
    pending_preview: Option<Task<()>>,
    typesetter: RefCell<persian::Typesetter>,
    labels: RefCell<LabelCache>,
    lines: Vec<(Arc<RenderImage>, f32)>,
    poster: Arc<Image>,
    sample: Arc<RenderImage>,
    frame: Option<Arc<RenderImage>>,
    overlay: Option<inspector::Overlay>,
    drag: Option<inspector::Drag>,
    #[cfg(test)]
    caption_handle: ScrollHandle,
    playing: Option<Task<()>>,
    position: u64,
    duration: u64,
    mute: bool,
    transcript_scroll: ScrollHandle,
    timeline: ScrollHandle,
    revision: usize,
    confirmation: MessageDialog,
    busy: bool,
    status: String,
    error: bool,
    edited: bool,
    output: Option<PathBuf>,
}

// During a GPUI event the active window is temporarily absent from App.windows.
// Defer atlas eviction until the window has been put back.
fn release_image(image: Arc<RenderImage>, cx: &mut App) {
    cx.defer(move |app| app.drop_image(image, None));
}

impl Studio {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let studio = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(studio) = studio.upgrade() else {
                return true;
            };
            let s = studio.read(cx);
            if !s.has_unsaved_edits(cx) {
                return true;
            }
            let answer = window.prompt(
                PromptLevel::Warning,
                s.tr(
                    "Discard unsaved caption edits and close?",
                    "تغییرات ذخیره‌نشدهٔ زیرنویس حذف شوند و برنامه بسته شود؟",
                ),
                None,
                &[
                    PromptButton::cancel(s.tr("Keep editing", "ادامهٔ ویرایش")),
                    PromptButton::new(s.tr("Discard and close", "حذف و بستن")),
                ],
                cx,
            );
            window
                .spawn(cx, async move |cx| {
                    if answer.await == Ok(1) {
                        let _ = cx.update(|window, _| window.remove_window());
                    }
                })
                .detach();
            false
        });
        let db = Library::local();
        let prefs = db.load();
        Theme::global_mut(cx).font_size = px(18. * prefs.zoom as f32 / 100.);
        let style = Style {
            font: prefs.font.clone(),
            caption_x: prefs.caption_x,
            caption_y: prefs.caption_y,
            ..Default::default()
        };
        let mut typesetter = persian::Typesetter::new();
        let sample = typesetter.poster();
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        let mut s = Self {
            db,
            prefs,
            style,
            tab: Tab::Studio,
            focus: cx.focus_handle(),
            search,
            installed_only: false,
            show_setup: false,
            progress: None,
            update: updates::State::Idle,
            video: None,
            language: 0,
            cues: vec![],
            selected: None,
            draft: None,
            pending_preview: None,
            typesetter: RefCell::new(typesetter),
            labels: RefCell::default(),
            lines: vec![],
            poster: Arc::new(Image::from_bytes(
                ImageFormat::Svg,
                include_bytes!("../assets/tehran.svg").to_vec(),
            )),
            sample,
            frame: None,
            overlay: None,
            drag: None,
            #[cfg(test)]
            caption_handle: ScrollHandle::new(),
            playing: None,
            position: 0,
            duration: 0,
            mute: false,
            transcript_scroll: ScrollHandle::new(),
            timeline: ScrollHandle::new(),
            revision: 0,
            confirmation: MessageDialog::new()
                .set_parent(&dialogs::Parent(window))
                .set_title("Motarjem")
                .set_buttons(MessageButtons::OkCancel),
            busy: false,
            status: String::new(),
            error: false,
            edited: false,
            output: None,
        };
        s.ready();
        if !cfg!(test) {
            s.check_update(false, cx);
        }
        if let Some(file) = std::env::args_os()
            .nth(1)
            .and_then(|p| std::path::absolute(p).ok())
        {
            s.open(file, cx);
        }
        s
    }

    fn tr(&self, en: &'static str, fa: &'static str) -> &'static str {
        if self.prefs.fa { fa } else { en }
    }
    fn ready(&mut self) {
        self.status(self.tr(
            "Ready • Processing stays on this PC",
            "آماده • پردازش روی همین رایانه انجام می‌شود",
        ))
    }
    fn status(&mut self, text: impl Into<String>) {
        self.status = text.into();
        self.error = false;
        self.output = None;
    }
    fn fail(&mut self, e: anyhow::Error) {
        self.status(if self.prefs.fa {
            match e.to_string().as_str() {
                t if t.contains("No speech") => {
                    "گفتاری پیدا نشد. زبان و صدای ویدیو را بررسی کنید.".to_owned()
                }
                t if t.contains("filename") => "نام دیگری برای ذخیرهٔ فایل انتخاب کنید.".to_owned(),
                t if t.contains("caption text") => {
                    "برای خروجی گرفتن، متن زیرنویس را وارد کنید.".to_owned()
                }
                _ => format!("خطا در انجام عملیات • {e}"),
            }
        } else {
            format!("{e:#}")
        });
        self.error = true;
    }
    fn has_unsaved_edits(&self, cx: &App) -> bool {
        self.edited
            || self
                .draft
                .as_ref()
                .is_some_and(|(i, input)| input.read(cx).value().trim() != self.cues[*i].text)
    }

    fn persist(&mut self) {
        if let Err(e) = self.db.save(&self.prefs) {
            self.fail(e);
        }
    }
    fn browse(&mut self, window: &Window, cx: &mut Context<Self>) {
        let picker = FileDialog::new()
            .set_parent(&dialogs::Parent(window))
            .add_filter(
                self.tr("Video", "ویدیو"),
                &["mp4", "mov", "mkv", "webm", "m4v", "avi", "mts"],
            );
        self.dialog(
            cx,
            move || {
                #[cfg(test)]
                let picker = dialogs::picker_test::prepare(picker);
                picker.pick_file()
            },
            |s, file, cx| {
                if let Some(path) = file {
                    s.open(path, cx)
                }
            },
        );
    }
    fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.busy || !path.is_file() {
            return;
        }
        if self.edited {
            self.confirm(
                self.tr(
                    "Discard your edits and open another video?",
                    "تغییرات حذف شوند و ویدیوی دیگری باز شود؟",
                ),
                cx,
                move |s, cx| s.load_video(path, cx),
            );
        } else {
            self.load_video(path, cx)
        }
    }
    fn load_video(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.stop();
        self.drag = None;
        self.tab = Tab::Studio;
        self.revision += 1;
        self.clear_frame(cx);
        self.video = Some(path);
        self.cues.clear();
        self.refresh_lines(cx);
        self.selected = None;
        self.position = 0;
        self.duration = 0;
        self.edited = false;
        self.status(self.tr(
            "Choose the spoken language, then generate captions.",
            "زبان گفتار را انتخاب کنید و زیرنویس بسازید.",
        ));
        if self.db.ready("video") {
            self.preview(cx)
        } else {
            self.status(self.tr(
                "Download FFmpeg to preview and export video.",
                "برای پیش‌نمایش و خروجی ویدیو، ابزار ویدیو را دانلود کنید.",
            ));
            self.tab = Tab::Tools;
            cx.notify();
        }
    }

    fn stop(&mut self) {
        if self.playing.take().is_some() {
            self.status(self.tr("Paused", "پخش متوقف شد"));
        }
    }
    fn clear_frame(&mut self, cx: &mut Context<Self>) {
        if let Some(overlay) = self.overlay.take() {
            release_image(overlay.image, cx)
        }
        if let Some(frame) = self.frame.take() {
            release_image(frame, cx)
        }
    }
    fn highlight(&mut self) {
        let active = self
            .cues
            .iter()
            .position(|c| c.start <= self.position && self.position < c.end);
        if self.selected != active {
            self.selected = active;
            if let Some(i) = active {
                self.transcript_scroll.scroll_to_item(i);
            }
        }
    }
    fn seek(&mut self, time: u64, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let restart = self.playing.is_some();
        self.stop();
        self.position = time.min(self.duration.saturating_sub(60));
        self.highlight();
        if restart {
            self.play(cx)
        } else {
            self.preview(cx)
        }
    }
    fn play(&mut self, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            self.stop();
            cx.notify();
            return;
        }
        let Some(video) = self.video.clone() else {
            return;
        };
        if self.position + 80 >= self.duration {
            self.position = 0;
        }
        self.revision += 1;
        let start = self.position;
        self.status(self.tr("Playing preview", "در حال پخش پیش‌نمایش"));
        let rx = player::play(
            self.db.clone(),
            video,
            self.cues.clone(),
            self.style.clone(),
            start,
            self.mute,
        );
        self.playing = Some(cx.spawn(async move |this, cx| {
            let mut first = true;
            while let Ok(picture) = rx.recv().await {
                let Ok(playing) = this.update(cx, |s, cx| {
                    match picture {
                        Ok(frame) => {
                            if first && !s.mute && !frame.sound {
                                s.status(s.tr(
                                    "Playing without audio • Check the track or output device",
                                    "پخش بی‌صدا • صدا یا دستگاه خروجی را بررسی کنید",
                                ));
                            }
                            first = false;
                            s.position = frame.ms;
                            s.clear_frame(cx);
                            s.frame = Some(frame.data);
                            s.highlight();
                        }
                        Err(e) => {
                            s.stop();
                            s.fail(e);
                            cx.notify();
                            return false;
                        }
                    }
                    cx.notify();
                    true
                }) else {
                    break;
                };
                if !playing {
                    return;
                }
            }
            this.update(cx, |s, cx| {
                s.stop();
                s.position = s.duration;
                s.status(s.tr("Preview finished", "پیش‌نمایش به پایان رسید"));
                cx.notify()
            })
            .ok();
        }));
        cx.notify()
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        self.stop();
        let Some(video) = self.video.clone() else {
            return;
        };
        let mut cue = self.selected.map(|i| self.cues[i].clone());
        if let (Some((_, input)), Some(cue)) = (&self.draft, &mut cue) {
            cue.text = input.read(cx).value();
        }
        let style = self.style.clone();
        let time = self.position;
        let db = self.db.clone();
        self.revision += 1;
        let rev = self.revision;

        let renderer = cx.svg_renderer();
        let duration = self.duration;
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let len = if duration == 0 {
                media::duration(&db, &video)?
            } else {
                duration
            };
            // Decode directly. GPUI's normal asset cache would retain every distinct still.
            let bytes = media::preview_at(&db, &video, None, &style, time)?;
            let overlay = cue
                .filter(|c| !c.text.trim().is_empty())
                .map(|c| inspector::Overlay::render(&db, &c, &style))
                .transpose()?;
            let frame = Image::from_bytes(ImageFormat::Png, bytes).to_image_data(renderer)?;
            anyhow::Ok((frame, len, overlay))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                if s.revision != rev {
                    return;
                }
                match result {
                    Ok((frame, len, overlay)) => {
                        s.duration = len;
                        s.clear_frame(cx);
                        s.overlay = overlay;
                        s.frame = Some(frame);
                    }
                    Err(e) => {
                        s.clear_frame(cx);
                        s.fail(e)
                    }
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
    }
    fn generate(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.stop();
        let lang = LANGUAGES[self.language].0;
        let missing = self.db.needed(&self.prefs, lang);
        if !missing.is_empty() {
            self.install(missing, None, true, cx);
            return;
        }
        if self.edited {
            self.confirm(
                self.tr(
                    "Replace your edited captions?",
                    "زیرنویس‌های ویرایش‌شده جایگزین شوند؟",
                ),
                cx,
                move |s, cx| s.transcribe(video, lang, cx),
            );
        } else {
            self.transcribe(video, lang, cx)
        }
    }

    fn transcribe(&mut self, video: PathBuf, lang: &'static str, cx: &mut Context<Self>) {
        self.busy = true;
        self.status(self.tr(
            "Generating Farsi captions locally…",
            "در حال ساخت زیرنویس فارسی روی رایانه…",
        ));
        let (db, prefs) = (self.db.clone(), self.prefs.clone());
        let task = cx
            .background_executor()
            .spawn(async move { media::generate(&db, &video, lang, &prefs) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(cues) => {
                        s.cues = cues;
                        s.show_setup = false;
                        s.refresh_lines(cx);
                        s.selected = Some(0);
                        s.edited = false;
                        s.position = s.cues[0].start;
                        s.transcript_scroll.scroll_to_top_of_item(0);
                        s.status(s.tr(
                            "Play the video or select a caption to review it.",
                            "ویدیو را پخش کنید یا برای بررسی، زیرنویسی را انتخاب کنید.",
                        ));
                        s.preview(cx);
                    }
                    Err(e) => s.fail(e),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }

    fn save(&mut self, srt: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else {
            return;
        };
        if self.busy || self.cues.is_empty() {
            return;
        }
        let ext = if srt { "srt" } else { "mp4" };
        let name = video.file_stem().unwrap_or_default().to_string_lossy();
        let dialog = FileDialog::new()
            .set_parent(&dialogs::Parent(window))
            .set_file_name(format!("{name}-fa.{ext}"))
            .set_directory(video.parent().unwrap())
            .add_filter(
                if srt {
                    self.tr("Subtitles", "زیرنویس")
                } else {
                    self.tr("Video", "ویدیو")
                },
                &[ext],
            );
        self.dialog(
            cx,
            move || dialog.save_file(),
            move |s, path, cx| {
                if let Some(mut path) = path {
                    path.set_extension(ext);
                    s.write_output(video, path, srt, cx);
                }
            },
        );
    }

    fn write_output(&mut self, video: PathBuf, path: PathBuf, srt: bool, cx: &mut Context<Self>) {
        let cues = self.cues.clone();
        let style = self.style.clone();
        let db = self.db.clone();
        self.busy = true;
        self.status(if srt {
            self.tr("Saving subtitles…", "در حال ذخیرهٔ زیرنویس…")
        } else {
            self.tr("Rendering 1080 × 1920 video…", "در حال ساخت ویدیوی عمودی…")
        });
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            if srt {
                media::save_srt(&path, &cues)
            } else {
                media::export(&db, &video, &path, &cues, &style)
            }
            .map(|()| path)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(file) => {
                        s.edited = false;
                        s.status(format!("{} {}", s.tr("Saved", "ذخیره شد"), file.display()));
                        s.output = Some(file);
                    }
                    Err(e) => s.fail(e),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
fn init_ui(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![std::borrow::Cow::Borrowed(include_bytes!(
            "../assets/Inter.ttf"
        ))])
        .expect("embedded Inter font");
    gpui_component::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::global_mut(cx).font_family = "Inter".into();
}

fn main() {
    Application::new().with_assets(inspector::Assets).run(|cx| {
        init_ui(cx);
        let theme = Theme::global_mut(cx);
        theme.primary = rgb(LILAC).into();
        theme.primary_foreground = rgb(CANVAS).into();
        theme.primary_hover = rgb(0xd2c8ff).into();
        theme.primary_active = rgb(0xaf99fb).into();
        let bounds = Bounds::centered(None, size(px(1100.), px(780.)), cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Motarjem".into()),
                    ..gpui_component::TitleBar::title_bar_options()
                }),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(950.), px(620.))),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Studio::new(window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            },
        )
        .unwrap();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.activate(true);
    });
}

#[::core::prelude::v1::test]
#[ignore = "exercises native GPUI and DirectWrite on Windows"]
fn render_windows_studio() {
    fn press(key: &str, w: &mut Window, cx: &mut App) {
        w.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    let passed = std::sync::Arc::new(AtomicBool::new(false));
    let result = passed.clone();
    Application::new()
        .with_assets(inspector::Assets)
        .run(move |cx| {
            init_ui(cx);
            let mut studio = None;
            let window = cx
                .open_window(
                    WindowOptions {
                        titlebar: Some(gpui_component::TitleBar::title_bar_options()),
                        show: false,
                        focus: false,
                        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(950.), px(620.)),
                            cx,
                        ))),
                        ..Default::default()
                    },
                    |w, cx| {
                        let view = cx.new(|cx| Studio::new(w, cx));
                        studio = Some(view.clone());
                        cx.new(|cx| Root::new(view, w, cx))
                    },
                )
                .unwrap();
            let studio = studio.unwrap();
            let prefs = tempfile::tempdir().unwrap();
            studio.update(cx, |s, _| {
                s.db = Library(prefs.path().to_owned());
                s.prefs.font = NOTO.into();
                s.style.font = NOTO.into();
            });
            AnyWindowHandle::from(window)
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear();
                    press("ctrl-0", w, cx);
                    press("ctrl-=", w, cx);
                    assert_eq!(studio.read(cx).prefs.zoom, 110);
                    press("ctrl-0", w, cx);
                    assert_eq!(studio.read(cx).prefs.zoom, 100);
                })
                .unwrap();
            for (fa, zoom) in [
                (false, 100),
                (true, 80),
                (false, 150),
                (true, 150),
                (true, 100),
            ] {
                AnyWindowHandle::from(window)
                    .update(cx, |_, w, cx| {
                        studio.update(cx, |s, cx| {
                            s.prefs.fa = fa;
                            if zoom != s.prefs.zoom as i16 {
                                s.zoom(zoom - s.prefs.zoom as i16, w, cx);
                            }
                        });
                    })
                    .unwrap();
                for tab in [
                    Tab::Studio,
                    Tab::Models,
                    Tab::Fonts,
                    Tab::Tools,
                    Tab::Studio,
                ] {
                    studio.update(cx, |s, cx| {
                        s.tab = tab;
                        s.prefs.fa = fa;
                        s.ready();
                        if tab == Tab::Tools && s.cues.is_empty() {
                            s.video = Some("sample.mp4".into());
                            s.duration = 10_000;
                            s.cues.push(Cue {
                                start: 0,
                                end: 3000,
                                text: "سلام دنیا".into(),
                            });
                            s.refresh_lines(cx);
                        }
                        cx.notify();
                    });
                    AnyWindowHandle::from(window)
                        .update(cx, |_, w, cx| {
                            w.refresh();
                            w.draw(cx).clear();
                        })
                        .unwrap();
                    if tab == Tab::Fonts {
                        let labels = studio.read(cx).labels.borrow();
                        assert!(FONTS.iter().all(|font| labels.contains_key(&(
                            font.name.clone(),
                            0,
                            0,
                            0
                        ))));
                    }
                }
                let bounds = studio.read(cx).timeline.bounds();
                assert!(f32::from(bounds.size.width) > 150., "Missing seek bar");
                let viewport = AnyWindowHandle::from(window)
                    .update(cx, |_, w, _| w.viewport_size())
                    .unwrap();
                assert!(
                    bounds.bottom() < viewport.height
                        && bounds.left() >= px(0.)
                        && bounds.right() <= viewport.width
                );
                assert_eq!(studio.read(cx).prefs.zoom as i16, zoom);
                AnyWindowHandle::from(window)
                    .update(cx, |_, w, cx| {
                        studio.update(cx, |s, cx| {
                            s.video = None;
                            s.edit(0, w, cx);
                        });
                        w.refresh();
                        w.draw(cx).clear();
                        let input = studio.read(cx).draft.as_ref().unwrap().1.clone();
                        input.update(cx, |input, cx| {
                            input.replace_text_in_range(Some(0..9), "من گرسنمه.\n123", w, cx);
                            assert_eq!(input.value(), "من گرسنمه.\n۱۲۳");
                            assert_eq!(
                                input.text_for_range(11..14, &mut None, w, cx).unwrap(),
                                "۱۲۳"
                            );
                        });
                        w.draw(cx).clear();
                        assert!(studio.read(cx).has_unsaved_edits(cx));
                        press("ctrl-z", w, cx);
                        assert!(!studio.read(cx).has_unsaved_edits(cx));
                        assert_eq!(input.read(cx).value(), "سلام دنیا");
                        press("ctrl-y", w, cx);
                        assert_eq!(input.read(cx).value(), "من گرسنمه.\n۱۲۳");
                        press("ctrl-a", w, cx);
                        press("1", w, cx);
                        press("enter", w, cx);
                        press("2", w, cx);
                        assert_eq!(input.read(cx).value(), "۱\n۲");
                        press("escape", w, cx);
                        assert!(studio.read(cx).draft.is_none());
                        studio.update(cx, |s, cx| {
                            assert_eq!(s.cues[0].text, "سلام دنیا");
                            s.edit(0, w, cx);
                            s.draft.as_ref().unwrap().1.update(cx, |input, cx| {
                                input.replace_text_in_range(Some(0..9), "سلام 123!", w, cx);
                            });
                        });
                        w.draw(cx).clear();
                        press("ctrl-enter", w, cx);
                        studio.update(cx, |s, cx| {
                            assert_eq!(s.cues[0].text, "سلام ۱۲۳!");
                            assert!(s.has_unsaved_edits(cx));
                            s.edited = false;
                            s.cues[0].text = "سلام دنیا".into();
                            s.refresh_lines(cx);
                            s.video = Some("sample.mp4".into());
                        });
                    })
                    .unwrap();
            }
            AnyWindowHandle::from(window)
                .update(cx, |_, w, cx| {
                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
                    // Post to the hidden test window so messages run after GPUI
                    // releases its app borrow. No global pointer movement.
                    studio.update(cx, |s, cx| {
                        s.edited = true;
                        s.video = None;
                        s.style.caption_x = 50;
                        s.style.caption_y = 75;
                        s.prefs.caption_x = 50;
                        s.prefs.caption_y = 75;
                        cx.notify();
                    });
                    w.refresh();
                    w.draw(cx).clear();
                    let start = studio.read(cx).caption_handle.bounds().center();
                    let end = start + point(px(20.), px(-35.));
                    let RawWindowHandle::Win32(handle) =
                        HasWindowHandle::window_handle(w).unwrap().as_raw()
                    else {
                        unreachable!()
                    };
                    for (msg, buttons, p) in [
                        (WM_MOUSEMOVE, 0, start),
                        (WM_LBUTTONDOWN, 1, start),
                        (WM_MOUSEMOVE, 1, end),
                        (WM_LBUTTONUP, 0, end),
                    ] {
                        let x = (f32::from(p.x) * w.scale_factor()).round() as isize;
                        let y = (f32::from(p.y) * w.scale_factor()).round() as isize;
                        unsafe {
                            assert_ne!(
                                PostMessageW(
                                    handle.hwnd.get() as HWND,
                                    msg,
                                    buttons,
                                    x | (y << 16)
                                ),
                                0
                            );
                        }
                    }
                    dialogs::picker_test::cancel_close(w);
                })
                .unwrap();
            cx.spawn(async move |cx| {
                use dialogs::picker_test::{CANCELLED, SAMPLE};
                let sample =
                    std::env::var_os("MOTARJEM_SAMPLE").map(|p| std::path::absolute(p).unwrap());
                for _ in 0..200 {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let done = cx
                        .update(|app| {
                            let s = studio.read(app);
                            if s.edited {
                                if CANCELLED.swap(false, Ordering::SeqCst) {
                                    AnyWindowHandle::from(window)
                                        .update(app, |_, w, cx| {
                                            studio.update(cx, |s, cx| {
                                                assert!(s.drag.is_none());
                                                let saved = s.db.load();
                                                assert!(
                                                    saved.caption_x > 50 && saved.caption_y < 75,
                                                    "caption drag did not persist"
                                                );
                                                s.video = Some("sample.mp4".into());
                                                s.edited = false;
                                                s.browse(w, cx);
                                            })
                                        })
                                        .unwrap();
                                }
                                return false;
                            }
                            if s.busy {
                                return false;
                            }
                            if let Some(path) = SAMPLE.get() {
                                return s.video.as_ref() == Some(path)
                                    && s.duration > 0
                                    && s.frame.is_some();
                            }
                            if !CANCELLED.load(Ordering::SeqCst)
                                || s.video != Some("sample.mp4".into())
                                || s.cues.first().is_none_or(|c| c.text != "سلام دنیا")
                            {
                                return false;
                            }
                            let Some(path) = &sample else {
                                return true;
                            };
                            SAMPLE.set(path.clone()).unwrap();
                            AnyWindowHandle::from(window)
                                .update(app, |_, w, cx| studio.update(cx, |s, cx| s.browse(w, cx)))
                                .unwrap();
                            false
                        })
                        .unwrap();
                    if done {
                        result.store(true, Ordering::SeqCst);
                        break;
                    }
                }
                cx.update(|app| app.quit()).unwrap();
            })
            .detach();
        });
    assert!(
        passed.load(Ordering::SeqCst),
        "Close confirmation or video picker did not complete cleanly"
    );
}
