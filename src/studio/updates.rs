use super::{Status, Studio, windows::accessibility};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{Icon, Sizable, button::ButtonVariants};
use motarjem::library::amount;
use motarjem::update::{Feed, Release, Staged};

pub(super) enum State {
    Idle,
    Checking,
    Available(Release),
    Ready(Staged),
}

impl Studio {
    pub(super) fn check_update(&mut self, manual: bool, cx: &mut Context<Self>) {
        let Some(feed) = Feed::configured() else {
            return;
        };
        self.update = State::Checking;
        let task = cx.background_executor().spawn(async move { feed.check() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.update = State::Idle;
                match result {
                    Ok(Some(release)) => s.update = State::Available(release),
                    Ok(None) if manual && !s.busy => {
                        s.status(Status("Motarjem is up to date", "مترجم به‌روز است"))
                    }
                    Err(e) if manual && !s.busy => s.fail(
                        e,
                        Status(
                            "Couldn’t check for updates. Try again later.",
                            "بررسی به‌روزرسانی انجام نشد. بعداً دوباره تلاش کنید.",
                        ),
                    ),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn update_button(&self, cx: &Context<Self>) -> Option<accessibility::Control> {
        let feed = Feed::configured()?;
        let tip = match &self.update {
            State::Idle => format!(
                "{} • Motarjem {}",
                self.tr("Check for updates", "بررسی به‌روزرسانی"),
                env!("CARGO_PKG_VERSION")
            ),
            State::Checking => self.tr("Checking for updates…", "در حال بررسی…").into(),
            State::Available(r) => format!(
                "{} {} • {}",
                self.tr("Download Motarjem", "دانلود مترجم"),
                r.version,
                amount(r.size)
            ),
            State::Ready(_) => self
                .tr("Restart to install update", "راه‌اندازی دوباره برای نصب")
                .into(),
        };
        let checking = matches!(self.update, State::Checking);
        let actionable = matches!(self.update, State::Available(_) | State::Ready(_));
        Some(
            self.control("app-update")
                .small()
                .tab_stop(true)
                .icon(Icon::default().path("update.svg"))
                .when(actionable, |b| b.primary())
                .when(!actionable, |b| b.ghost())
                .rounded(px(18.))
                .tooltip(tip)
                .disabled(self.busy || checking)
                .loading(checking)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if s.busy {
                        return;
                    }
                    match &s.update {
                        State::Idle => s.check_update(true, cx),
                        State::Checking => {}
                        State::Available(r) => s.download_update(&feed, r.clone(), cx),
                        State::Ready(_) => s.restart_for_update(cx),
                    }
                })),
        )
    }

    fn restart_for_update(&mut self, cx: &mut Context<Self>) {
        if self.has_unsaved_edits(cx) {
            self.status(Status(
                "Export MP4 or save SRT before restarting.",
                "پیش از اجرای دوباره، ویدیو یا فایل زیرنویس را ذخیره کنید.",
            ));
            cx.notify();
            return;
        }
        let prompt = if self.video.is_some() {
            self.tr(
                "Install the update and restart Motarjem? This will close your video.",
                "به‌روزرسانی نصب و مترجم دوباره اجرا شود؟ ویدیوی فعلی بسته می‌شود.",
            )
        } else {
            self.tr(
                "Install the update and restart Motarjem?",
                "به‌روزرسانی نصب و مترجم دوباره اجرا شود؟",
            )
        };
        self.confirm(
            prompt,
            self.tr("Install and restart", "نصب و اجرای دوباره"),
            cx,
            |s, cx| {
                if let State::Ready(staged) = &s.update {
                    match staged.restart() {
                        Ok(()) => cx.quit(),
                        Err(e) => {
                            s.update = State::Idle;
                            s.fail(
                                e,
                                Status(
                                    "Couldn’t restart for the update. Check Details.",
                                    "مترجم دوباره اجرا نشد. جزئیات را بررسی کنید.",
                                ),
                            );
                        }
                    }
                }
            },
        );
    }

    fn download_update(&mut self, feed: &Feed, release: Release, cx: &mut Context<Self>) {
        self.stop();
        let progress = self.start_progress(release.size, cx);
        self.status(Status("Downloading Motarjem…", "در حال دانلود مترجم…"));
        let feed = feed.clone();
        let task = cx
            .background_executor()
            .spawn(async move { feed.stage(&release, &progress) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                s.progress = None;
                s.busy = false;
                match result {
                    Ok(staged) => {
                        s.update = State::Ready(staged);
                        s.status(Status(
                            "Update ready. Select the update arrow to install and restart.",
                            "به‌روزرسانی آماده است. برای نصب، دکمهٔ به‌روزرسانی را بزنید.",
                        ));
                    }
                    Err(e) if e.to_string() == "Cancelled" => {
                        s.status(Status("Download cancelled", "دانلود لغو شد"))
                    }
                    Err(e) => s.fail(
                        e,
                        Status(
                            "Couldn’t prepare the update. Try downloading it again.",
                            "به‌روزرسانی آماده نشد. دوباره آن را دانلود کنید.",
                        ),
                    ),
                }
                cx.notify()
            });
        })
        .detach();
        cx.notify()
    }
}
