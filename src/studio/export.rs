use super::{Status, Studio, windows::dialogs};
use gpui::*;
use motarjem::media;
use rfd::FileDialog;
use std::path::PathBuf;

impl Studio {
    pub(super) fn save(&mut self, srt: bool, window: &Window, cx: &mut Context<Self>) {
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
        let style = self.caption_style(cx);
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
                media::save_srt_with_digits(&path, &cues, style.appearance.persian_digits)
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
