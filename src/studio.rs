//! Studio state and the shared GPUI context for its workflows and views.

mod downloads;
mod editor;
mod export;
mod generation;
mod playback;
#[cfg(test)]
mod tests;
mod updates;
mod view;
mod windows;

use editor::{Change, inspector};
use gpui::*;
use gpui_component::input::{InputEvent, InputState};
use motarjem::{
    library::{Library, Progress, Settings},
    media::{Appearance, Cue},
};
use playback::Timeline;
use std::{cell::RefCell, collections::HashMap, path::PathBuf, sync::Arc};
use view::persian;
pub(super) use windows::run;
use windows::{accessibility, palette};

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
    legacy_python: bool,
    show_setup: bool,
    show_download_details: bool,
    inspector_scroll: ScrollHandle,
    expanded: bool,
    line_width: u32,
    progress: Option<(Arc<Progress>, u64)>,
    update: updates::State,
    video: Option<PathBuf>,
    language: usize,
    crop: bool,
    fill: inspector::FillPicker,
    effect_color: inspector::FillPicker,
    appearance: Appearance,
    sliders: inspector::Sliders,
    cues: Vec<Cue>,
    timeline: Timeline,
    draft: Option<Entity<editor::CaptionInput>>,
    pending_preview: Option<Task<()>>,
    typesetter: RefCell<persian::Typesetter>,
    labels: RefCell<LabelCache>,
    lines: HashMap<usize, view::CachedLine>,
    row_focus: Vec<FocusHandle>,
    frame: Option<Arc<RenderImage>>,
    overlay: Option<inspector::Overlay>,
    drag: Option<inspector::Drag>,
    #[cfg(test)]
    caption_handle: ScrollHandle,
    #[cfg(test)]
    preview_size: Size<Pixels>,
    playing: Option<Task<()>>,
    mute: bool,
    transcript_scroll: ListState,
    setup_scroll: ScrollHandle,
    packs_scroll: ScrollHandle,
    seek_track: ScrollHandle,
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
        cx.observe_window_activation(window, |s, window, cx| {
            if !window.is_window_active() {
                s.cancel_drag(cx);
                s.sliders.cancel_drag(cx);
                s.finish_fill(cx);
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
        palette::init(&prefs, cx);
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
            crop: false,
            fill: inspector::FillPicker::new(window, cx, false),
            effect_color: inspector::FillPicker::new(window, cx, true),
            appearance: Appearance::default(),
            sliders: inspector::Sliders::new(cx),
            tab: Tab::Studio,
            focus: cx.focus_handle(),
            search,
            installed_only: false,
            legacy_python: false,
            show_setup: false,
            show_download_details: false,
            inspector_scroll: ScrollHandle::new(),
            expanded: false,
            line_width: 480,
            progress: None,
            update: updates::State::Idle,
            video: None,
            language: 0,
            cues: vec![],
            timeline: Timeline::default(),
            draft: None,
            pending_preview: None,
            typesetter: RefCell::new(persian::Typesetter::new()),
            labels: RefCell::default(),
            lines: HashMap::new(),
            row_focus: vec![],
            frame: None,
            overlay: None,
            drag: None,
            #[cfg(test)]
            caption_handle: ScrollHandle::new(),
            #[cfg(test)]
            preview_size: Size::default(),
            playing: None,
            mute: false,
            transcript_scroll: ListState::new(0, ListAlignment::Top, px(160.)),
            setup_scroll: ScrollHandle::new(),
            packs_scroll: ScrollHandle::new(),
            seek_track: ScrollHandle::new(),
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
            || self.draft.as_ref().is_some_and(|input| {
                input.read(cx).draft.change(&self.cues, &self.prefs) != Change::Unchanged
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
}
