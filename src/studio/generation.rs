use super::{LANGUAGES, Source, Status, Studio};
use gpui::*;
use motarjem::media;
use std::path::PathBuf;

impl Studio {
    pub(super) fn generate(&mut self, cx: &mut Context<Self>) {
        let Some(video) = self.video.clone() else {
            return;
        };
        if self.busy || self.source != Source::WithAudio {
            return;
        }
        self.stop();
        let lang = LANGUAGES[self.language].0;
        let plan = self.db.plan_caption(&self.prefs, lang);
        if !plan.packages.is_empty() {
            self.install(plan, None, cx);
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
                        s.timeline.select_cue(0, &s.cues);
                        s.edited = false;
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
}
