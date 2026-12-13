#![windows_subsystem = "windows"]

mod accessibility;
mod dialogs;
mod downloads;
mod editor;
mod inspector;
mod palette;
mod persian;
use palette::colors;
mod titlebar;
mod updates;
mod view;
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{
    Disableable, Icon, IconName, Root, Sizable, Theme, ThemeMode,
    button::*,
    h_flex,
    input::{Input, InputEvent, InputState},
    scroll::{ScrollableElement, ScrollbarShow},
    v_flex,
};
use motarjem::{
    catalog::{self, MODELS, Role},
    library::{FONTS, Library, NOTO, Progress, Settings, TOOLS, amount, needs_conversion, size_of},
    media::{self, Cue, Style, clock},
    player,
};
use rfd::{FileDialog, MessageDialog};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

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

#[derive(Clone, Copy)]
struct Status(&'static str, &'static str);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Unchecked,
    Checking,
    Unreadable,
    VideoOnly,
    WithAudio,
}

struct Studio {
    access: accessibility::Bridge,
    seek_focus: FocusHandle,
    db: Library,
    prefs: Settings,
    tab: Tab,
    focus: FocusHandle,
    search: Entity<InputState>,
    installed_only: bool,
    show_setup: bool,
    show_download_details: bool,
    show_style: bool,
    expanded: bool,
    line_width: u32,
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
    lines: HashMap<usize, view::CachedLine>,
    row_focus: Vec<FocusHandle>,
    poster: Arc<Image>,
    sample: Arc<RenderImage>,
    frame: Option<Arc<RenderImage>>,
    overlay: Option<inspector::Overlay>,
    drag: Option<inspector::Drag>,
    #[cfg(test)]
    caption_handle: ScrollHandle,
    #[cfg(test)]
    preview_size: Size<Pixels>,
    playing: Option<Task<()>>,
    position: u64,
    duration: u64,
    mute: bool,
    transcript_scroll: ListState,
    setup_scroll: ScrollHandle,
    packs_scroll: ScrollHandle,
    timeline: ScrollHandle,
    revision: usize,
    window: AnyWindowHandle,
    busy: bool,
    status: Status,
    details: Option<String>,
    source: Source,
    loading: bool,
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
        palette::watch(cx);
        cx.observe_window_activation(window, |s, window, cx| {
            if !window.is_window_active() {
                s.cancel_drag(cx);
            }
        })
        .detach();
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
        cx.subscribe(&search, |s, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.packs_scroll.set_offset(Default::default());
                cx.notify()
            }
        })
        .detach();
        let mut s = Self {
            access: accessibility::Bridge::new(window, cx),
            seek_focus: cx.focus_handle().tab_stop(true),
            db,
            prefs,
            style,
            tab: Tab::Studio,
            focus: cx.focus_handle(),
            search,
            installed_only: false,
            show_setup: false,
            show_download_details: false,
            show_style: false,
            expanded: false,
            line_width: 480,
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
            lines: HashMap::new(),
            row_focus: vec![],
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
            #[cfg(test)]
            preview_size: Size::default(),
            playing: None,
            position: 0,
            duration: 0,
            mute: false,
            transcript_scroll: ListState::new(0, ListAlignment::Top, px(160.)),
            setup_scroll: ScrollHandle::new(),
            packs_scroll: ScrollHandle::new(),
            timeline: ScrollHandle::new(),
            revision: 0,
            window: window.window_handle(),
            busy: false,
            status: Status("", ""),
            details: None,
            source: Source::Unchecked,
            loading: false,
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
        self.status(Status(
            "Motarjem creates captions on this PC",
            "زیرنویس‌ها روی همین رایانه ساخته می‌شوند",
        ))
    }
    fn status(&mut self, text: Status) {
        self.status = text;
        self.error = false;
        self.details = None;
        self.output = None;
    }
    fn caption_warning(&self) -> Option<&'static str> {
        (self.draft.is_some() && !self.error && self.overlay.as_ref().is_some_and(|o| o.near_edge))
            .then(|| {
                self.tr(
                    "Caption near edge. Shorten or move it.",
                    "متن نزدیک لبه است. آن را کوتاه یا جابه‌جا کنید.",
                )
            })
    }
    fn status_text(&self) -> &'static str {
        // Expanded preview hides the editor and its inline warning.
        if self.expanded
            && let Some(warning) = self.caption_warning()
        {
            return warning;
        }
        self.tr(self.status.0, self.status.1)
    }
    fn fail(&mut self, e: anyhow::Error, fallback: Status) {
        self.status(match e.to_string().as_str() {
            "Empty caption layer" => Status(
                "No visible text. Check the caption or font.",
                "متن دیده نمی‌شود. زیرنویس یا قلم را بررسی کنید.",
            ),
            "No frame found at this caption time" => Status(
                "No preview here. Try another point on the timeline.",
                "این بخش نمایش داده نمی‌شود. نقطهٔ دیگری روی نوار پخش انتخاب کنید.",
            ),
            t if t.contains("No speech") => Status(
                "No speech detected. Check the audio and spoken language.",
                "گفتاری تشخیص داده نشد. صدا و زبان گفتار را بررسی کنید.",
            ),
            t if t.contains("caption text") => Status(
                "Enter caption text before exporting.",
                "برای خروجی گرفتن، متن زیرنویس را وارد کنید.",
            ),
            _ => fallback,
        });
        self.details = Some(format!("{e:#}"));
        self.error = true;
    }
    fn has_unsaved_edits(&self, cx: &App) -> bool {
        self.edited
            || self.draft.as_ref().is_some_and(|(i, input)| {
                self.position_changed() || input.read(cx).value().trim() != self.cues[*i].text
            })
    }

    fn persist(&mut self) {
        if let Err(e) = self.db.save(&self.prefs) {
            self.fail(
                e,
                Status(
                    "Settings weren’t saved. Check Details and try again.",
                    "تنظیمات ذخیره نشد. جزئیات را بررسی و دوباره تلاش کنید.",
                ),
            );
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
                    "Open another video and discard unsaved caption edits?",
                    "ویدیوی دیگری باز شود و تغییرات ذخیره‌نشدهٔ زیرنویس از دست برود؟",
                ),
                self.tr("Discard and open", "حذف تغییرات و باز کردن"),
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
        self.expanded = false;
        self.show_style = false;
        self.show_download_details = false;
        self.setup_scroll.set_offset(Default::default());
        self.source = Source::Unchecked;
        self.loading = false;
        self.video = Some(path);
        self.cues.clear();
        self.refresh_lines(cx);
        self.selected = None;
        self.position = 0;
        self.duration = 0;
        self.edited = false;
        if self.db.ready("video") {
            self.preview(cx)
        } else {
            self.status(Status(
                "Motarjem couldn’t find the video tools.",
                "مترجم ابزار پخش ویدیو را پیدا نکرد.",
            ));
            cx.notify();
        }
    }

    fn stop(&mut self) {
        if self.playing.take().is_some() {
            self.status(Status("Paused", "پخش متوقف شد"));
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
                self.reveal_cue(i);
            }
        }
    }
    fn seek(&mut self, time: u64, cx: &mut Context<Self>) {
        if self.busy || self.draft.is_some() || self.duration == 0 {
            return;
        }
        let restart = self.playing.is_some() && time < self.duration.saturating_sub(80);
        self.stop();
        self.position = time.min(self.duration);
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
        self.loading = false;
        let start = self.position;
        self.status(Status("Playing preview", "در حال پخش پیش‌نمایش"));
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
                            if first && !s.mute && !frame.sound && s.source != Source::VideoOnly {
                                s.status(Status(
                                    "No sound. Check the video and your speakers or headphones.",
                                    "صدا پخش نمی‌شود. صدای ویدیو و بلندگو یا هدفون را بررسی کنید.",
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
                            s.fail(
                                e,
                                Status(
                                    "Playback stopped. Try playing the video again.",
                                    "پخش متوقف شد. ویدیو را دوباره پخش کنید.",
                                ),
                            );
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
                s.status(Status("Preview finished", "پیش‌نمایش به پایان رسید"));
                cx.notify()
            })
            .ok();
        }));
        cx.notify()
    }
    fn probe(&mut self, video: PathBuf, cx: &mut Context<Self>) {
        let db = self.db.clone();
        if !db.ready("video") {
            return;
        }
        self.source = Source::Checking;
        self.status(Status("Checking video…", "در حال بررسی ویدیو…"));
        let revision = self.revision;
        let task = cx
            .background_executor()
            .spawn(async move { media::probe(&db, &video) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if s.revision != revision {
                    return;
                }
                match result {
                    Ok(info) => {
                        s.duration = info.duration;
                        if info.has_audio {
                            s.source = Source::WithAudio;
                            s.status(Status(
                                "Choose the spoken language and caption quality.",
                                "زبان گفتار و کیفیت زیرنویس را انتخاب کنید.",
                            ));
                        } else {
                            s.source = Source::VideoOnly;
                            s.status(Status(
                                "This video has no audio. You can still preview it.",
                                "این ویدیو صدا ندارد، اما می‌توانید آن را پخش کنید.",
                            ));
                        }
                        s.preview(cx);
                    }
                    Err(e) => {
                        s.source = Source::Unreadable;
                        s.status(Status(
                            "Video check failed. See Details.",
                            "برای بررسی خطای ویدیو، «جزئیات» را ببینید.",
                        ));
                        s.details = Some(format!("{e:#}"));
                        s.error = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn preview(&mut self, cx: &mut Context<Self>) {
        self.stop();
        let Some(video) = self.video.clone() else {
            return;
        };
        match self.source {
            Source::Unchecked => return self.probe(video, cx),
            Source::Checking | Source::Unreadable => return,
            Source::WithAudio | Source::VideoOnly => {}
        }
        self.loading = true;
        let mut cue = self.selected.map(|i| self.cues[i].clone());
        if let (Some((_, input)), Some(cue)) = (&self.draft, &mut cue) {
            cue.text = input.read(cx).value();
        }
        let style = self.style.clone();
        let time = self.position.min(self.duration.saturating_sub(60));
        let db = self.db.clone();
        self.revision += 1;
        let rev = self.revision;

        let renderer = cx.svg_renderer();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            // Decode directly. GPUI's normal asset cache would retain every distinct still.
            let bytes = media::preview_at(&db, &video, None, &style, time)?;
            let overlay = cue
                .filter(|c| !c.text.trim().is_empty())
                .map(|c| inspector::Overlay::render(&db, &c, &style))
                .transpose()?;
            let frame = Image::from_bytes(ImageFormat::Png, bytes).to_image_data(renderer)?;
            anyhow::Ok((frame, overlay))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                if s.revision != rev {
                    return;
                }
                s.loading = false;
                match result {
                    Ok((frame, overlay)) => {
                        s.clear_frame(cx);
                        s.overlay = overlay;
                        s.frame = Some(frame);
                    }
                    Err(e) => {
                        s.clear_frame(cx);
                        s.fail(
                            e,
                            Status(
                                "Preview failed. Try another point in the video.",
                                "پیش‌نمایش آماده نشد. زمان دیگری را در ویدیو انتخاب کنید.",
                            ),
                        )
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
        if self.busy || self.source != Source::WithAudio {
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
                    "Replace your captions? Unsaved edits will be lost.",
                    "زیرنویس‌ها جایگزین شوند؟ تغییرات ذخیره‌نشده از دست می‌روند.",
                ),
                self.tr("Replace captions", "جایگزینی زیرنویس‌ها"),
                cx,
                move |s, cx| s.transcribe(video, lang, cx),
            );
        } else {
            self.transcribe(video, lang, cx)
        }
    }

    fn transcribe(&mut self, video: PathBuf, lang: &'static str, cx: &mut Context<Self>) {
        self.busy = true;
        self.status(Status(
            "Creating Farsi captions on this PC…",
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
                        s.transcript_scroll.scroll_to(ListOffset::default());
                        s.status(Status(
                            "Captions ready. Click a caption to jump to it. Double-click to edit.",
                            "زیرنویس‌ها آماده‌اند. برای رفتن به هر زیرنویس کلیک کنید و برای ویرایش دوبار کلیک کنید.",
                        ));
                        s.preview(cx);
                    }
                    Err(e) => s.fail(
                        e,
                        Status(
                            "Couldn’t generate captions. Check Details and try again.",
                            "زیرنویس ساخته نشد. جزئیات را بررسی و دوباره تلاش کنید.",
                        ),
                    ),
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
        if self.cues.iter().all(|cue| cue.text.trim().is_empty()) {
            self.status(Status(
                "All captions are hidden. Edit one to add text.",
                "همهٔ زیرنویس‌ها پنهان‌اند. متن یکی را ویرایش کنید.",
            ));
            self.error = true;
            cx.notify();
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
            Status("Saving subtitles…", "در حال ذخیرهٔ زیرنویس…")
        } else {
            Status(
                "Exporting vertical video (1080 × 1920)…",
                "در حال ذخیرهٔ ویدیوی عمودی (۱۰۸۰ × ۱۹۲۰)…",
            )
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
                        s.status(if srt {
                            Status("SRT subtitles saved", "فایل زیرنویس SRT ذخیره شد")
                        } else {
                            Status("MP4 video exported", "ویدیوی MP4 ذخیره شد")
                        });
                        s.output = Some(file);
                    }
                    Err(e) => {
                        use std::io::{Error, ErrorKind};
                        let kind = e.root_cause().downcast_ref::<Error>().map(Error::kind);
                        let message = match kind {
                            Some(ErrorKind::AlreadyExists) => Status(
                                "File already exists. Choose a new name.",
                                "فایلی با این نام وجود دارد. نام دیگری انتخاب کنید.",
                            ),
                            Some(ErrorKind::PermissionDenied) => Status(
                                "Can’t save here. Choose another folder.",
                                "ذخیره نشد. پوشهٔ دیگری انتخاب کنید.",
                            ),
                            _ if srt => Status(
                                "Couldn’t save the SRT. Check Details and try again.",
                                "فایل SRT ذخیره نشد. جزئیات را بررسی و دوباره تلاش کنید.",
                            ),
                            _ => Status(
                                "MP4 export failed. Check Details and try again.",
                                "ویدیوی MP4 ذخیره نشد. جزئیات را بررسی و دوباره تلاش کنید.",
                            ),
                        };
                        s.fail(e, message);
                    }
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
    let theme = Theme::global_mut(cx);
    theme.font_family = "Inter".into();
    theme.scrollbar_show = ScrollbarShow::Always;
    palette::init(cx);
}

fn main() {
    Application::new().with_assets(inspector::Assets).run(|cx| {
        init_ui(cx);
        let bounds = titlebar::initial_bounds(cx);
        cx.open_window(
            WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Motarjem".into()),
                    ..gpui_component::TitleBar::title_bar_options()
                }),
                show: false,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(titlebar::minimum_size()),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(|cx| Studio::new(window, cx));
                window.activate_window();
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
                    if tab == Tab::Fonts && fa && zoom == 150 {
                        AnyWindowHandle::from(window)
                            .update(cx, |_, w, cx| {
                                let scroll = studio.read(cx).packs_scroll.clone();
                                w.focus(&studio.read(cx).focus);
                                assert_eq!(scroll.offset().y, px(0.));
                                for _ in 0..20 {
                                    w.focus_next();
                                    w.draw(cx).clear();
                                    if scroll.offset().y < px(0.) {
                                        break;
                                    }
                                }
                                assert!(
                                    scroll.offset().y < px(0.),
                                    "Tab left focus outside the font list"
                                );
                            })
                            .unwrap();
                    }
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
                let regular = studio.read(cx).preview_size;
                assert!(regular.height >= px(285.), "Preview too small at {zoom}%");
                assert!((regular.width * (16. / 9.) - regular.height).abs() < px(1.));
                assert!(
                    studio
                        .read(cx)
                        .transcript_scroll
                        .viewport_bounds()
                        .size
                        .height
                        >= px(270.)
                );
                AnyWindowHandle::from(window)
                    .update(cx, |_, w, cx| {
                        studio.update(cx, |s, cx| {
                            s.show_style = true;
                            cx.notify();
                        });
                        w.refresh();
                        w.draw(cx).clear();
                        assert!(studio.read(cx).preview_size.height >= px(285.));
                        studio.update(cx, |s, cx| s.toggle_preview(w, cx));
                        w.refresh();
                        w.draw(cx).clear();
                        assert!(studio.read(cx).preview_size.height > regular.height);
                        press("escape", w, cx);
                        assert!(!studio.read(cx).expanded);
                        studio.update(cx, |s, cx| {
                            s.show_style = false;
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
                        studio.update(cx, |s, cx| s.toggle_preview(w, cx));
                        w.draw(cx).clear();
                        press("escape", w, cx);
                        w.draw(cx).clear();
                        assert!(studio.read(cx).draft.is_some() && !studio.read(cx).expanded);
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
                    // A jump across unmeasured rows must expose the target without
                    // rasterizing every preceding line. Keep the editor's own keys.
                    studio.update(cx, |s, cx| {
                        s.cues.extend((1..250).map(|i| {
                            Cue {
                                start: i * 1000,
                                end: (i + 1) * 1000,
                                text: "امروز می‌خواهیم دربارهٔ تهران صحبت کنیم."
                                    .repeat((i % 3 + 1) as usize),
                            }
                        }));
                        s.duration = 250_000;
                        s.refresh_lines(cx);
                        assert!(s.lines.is_empty());
                        s.reveal_cue(180);
                        cx.notify();
                    });
                    w.refresh();
                    w.draw(cx).clear();
                    assert!(studio.read(cx).lines.contains_key(&180));
                    assert!(studio.read(cx).lines.len() < 25);
                    studio.update(cx, |s, cx| {
                        s.video = None;
                        s.click_cue(180, 1, w, cx);
                        assert_eq!(s.position, 180_000);
                        assert!(s.draft.is_none());
                        s.click_cue(180, 2, w, cx);
                        assert_eq!(s.draft.as_ref().map(|d| d.0), Some(180));
                    });
                    w.draw(cx).clear();
                    press("pagedown", w, cx);
                    assert_eq!(studio.read(cx).position, 180_000);
                    press("escape", w, cx);
                    assert!(studio.read(cx).draft.is_none());
                    w.draw(cx).clear();
                    press("pagedown", w, cx);
                    assert_eq!(studio.read(cx).position, 181_000);
                    press("pageup", w, cx);
                    assert_eq!(studio.read(cx).position, 180_000);
                    studio.update(cx, |s, cx| {
                        s.cues.truncate(1);
                        s.position = 0;
                        s.selected = Some(0);
                        s.duration = 10_000;
                        s.refresh_lines(cx);
                    });
                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                    use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
                    // Post to the hidden test window so messages run after GPUI
                    // releases its app borrow. No global pointer movement.
                    studio.update(cx, |s, cx| {
                        s.video = None;
                        s.check_draft_placement(w, cx);
                        s.edited = true;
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
