//! Open, probe, seek and render the current video.

mod timeline;
pub(super) use timeline::Timeline;

use super::{Source, Status, Studio, Tab, editor::inspector, release_image, windows::dialogs};
use gpui::*;
use motarjem::{media, player};
use rfd::FileDialog;
use std::path::PathBuf;

impl Studio {
    pub(super) fn browse(&mut self, window: &Window, cx: &mut Context<Self>) {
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
    pub(super) fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) {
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
        self.fill.close();
        self.effect_color.close();
        self.sliders.cancel_drag(cx);
        self.inspector_scroll.set_offset(Default::default());
        self.show_download_details = false;
        self.setup_scroll.set_offset(Default::default());
        self.source = Source::Unchecked;
        self.loading = false;
        self.video = Some(path);
        self.cues.clear();
        self.refresh_lines(cx);
        self.timeline = Timeline::default();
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

    pub(super) fn stop(&mut self) {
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
    pub(super) fn move_playhead(&mut self, time: u64) {
        let previous = self.timeline.selected();
        self.timeline.set_position(time, &self.cues);
        if let Some(i) = self.timeline.selected()
            && previous != Some(i)
        {
            self.reveal_cue(i);
        }
    }

    pub(super) fn seek(&mut self, time: u64, cx: &mut Context<Self>) {
        if self.busy || self.draft.is_some() || self.timeline.duration() == 0 {
            return;
        }
        let playing = self.playing.is_some();
        self.stop();
        self.move_playhead(time);
        let restart = playing && !self.timeline.near_end();
        if restart {
            self.play(cx)
        } else {
            self.preview(cx)
        }
    }
    pub(super) fn play(&mut self, cx: &mut Context<Self>) {
        if self.playing.is_some() {
            self.stop();
            cx.notify();
            return;
        }
        let Some(video) = self.video.clone() else {
            return;
        };
        if self.timeline.near_end() {
            self.move_playhead(0);
        }
        self.revision += 1;
        self.loading = false;
        let start = self.timeline.position();
        self.status(Status("Playing preview", "در حال پخش پیش‌نمایش"));
        let rx = player::play(
            self.db.clone(),
            video,
            self.cues.clone(),
            self.caption_style(cx),
            start,
            self.mute,
        );
        self.playing = Some(cx.spawn(async move |this, cx| {
            let mut first = true;
            while let Ok(picture) = rx.recv().await {
                let Ok(true) = this.update(cx, |s, cx| {
                    match picture {
                        Ok(frame) => {
                            if first && !s.mute && !frame.sound && s.source != Source::VideoOnly {
                                s.status(Status(
                                    "No sound. Check the video and your speakers or headphones.",
                                    "صدا پخش نمی‌شود. صدای ویدیو و بلندگو یا هدفون را بررسی کنید.",
                                ));
                            }
                            first = false;
                            s.move_playhead(frame.ms);
                            s.clear_frame(cx);
                            s.frame = Some(frame.data);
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
                    return;
                };
            }
            this.update(cx, |s, cx| s.finish_playback(cx)).ok();
        }));
        cx.notify()
    }

    pub(super) fn finish_playback(&mut self, cx: &mut Context<Self>) {
        self.stop();
        self.move_playhead(self.timeline.duration());
        self.status(Status("Preview finished", "پیش‌نمایش به پایان رسید"));
        cx.notify();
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
                        s.timeline.set_duration(info.duration, &s.cues);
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
    pub(super) fn preview(&mut self, cx: &mut Context<Self>) {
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
        let cue = match &self.draft {
            Some(input) => Some(input.read(cx).draft.cue.clone()),
            None => self.timeline.selected().map(|i| self.cues[i].clone()),
        };
        let style = self.caption_style(cx);
        let time = self
            .timeline
            .position()
            .min(self.timeline.duration().saturating_sub(60));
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
                s.clear_frame(cx);
                match result {
                    Ok((frame, overlay)) => {
                        s.overlay = overlay;
                        s.frame = Some(frame);
                    }
                    Err(e) => s.fail(
                        e,
                        Status(
                            "Preview failed. Try another point in the video.",
                            "پیش‌نمایش آماده نشد. زمان دیگری را در ویدیو انتخاب کنید.",
                        ),
                    ),
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
    }
}
