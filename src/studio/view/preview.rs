use super::PREVIEW_SHARE;
use crate::studio::{Source, Studio, windows::palette::colors};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{IconName, h_flex, v_flex};

impl Studio {
    pub(in crate::studio) fn toggle_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_drag(cx);
        self.expanded = !self.expanded;
        if !self.expanded
            && let Some(input) = &self.draft
        {
            window.focus(&input.read(cx).focus);
        } else {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    fn picture(&self, loaded: bool, needs_tools: bool, height: f32, cx: &Context<Self>) -> Div {
        let width = height * 9. / 16.;
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded_xl()
            .bg(rgb(colors().surface(0x080c15)))
            .flex()
            .items_center()
            .justify_center();
        if !loaded {
            // GPUI rasterizes embedded SVGs at 2x, giving the poster a 720×1280 texture.
            screen = screen.child(
                super::assets::artwork("tehran.svg")
                    .size_full()
                    .rounded_xl(),
            );
        } else if let Some(frame) = self.frame.clone() {
            screen = screen.child(img(frame).size_full());
        } else {
            let loading = self.loading || self.source == Source::Checking || self.playing.is_some();
            let msg = if loading && !needs_tools {
                self.tr("Loading…", "در حال بارگذاری…")
            } else {
                self.tr("Preview unavailable", "پیش‌نمایش در دسترس نیست")
            };
            screen = screen.child(self.text(msg, 14., colors().soft, (width - 10.).max(1.)));
        }
        if needs_tools {
            screen
        } else {
            self.caption_canvas(screen, width, height, cx)
        }
    }

    pub(super) fn screen(&self, window: &Window, needs_tools: bool, cx: &Context<Self>) -> Div {
        let loaded = self.video.is_some() && (!needs_tools || !self.cues.is_empty());
        let compact = loaded
            && !self.expanded
            && f32::from(window.viewport_size().height) < 560. + 155. * self.scale();
        // Fit the frame to the space left after layout, including wrapped status messages.
        // The image and its drag target share the same 9:16 bounds.
        let studio = cx.entity();
        let picture = canvas(
            move |bounds, window, cx| {
                let height =
                    f32::from(bounds.size.height).min(f32::from(bounds.size.width) * 16. / 9.);
                let size = size(px(height * 9. / 16.), px(height));
                let mut frame = studio.update(cx, |s, cx| {
                    #[cfg(test)]
                    {
                        s.preview_size = size;
                    }
                    s.picture(loaded, needs_tools, height, cx)
                        .into_any_element()
                });
                frame.prepaint_as_root(
                    bounds.center() - point(size.width / 2., size.height / 2.),
                    size.map(AvailableSpace::Definite),
                    window,
                    cx,
                );
                frame
            },
            |_, mut frame, window, cx| frame.paint(window, cx),
        )
        .flex_1()
        .min_w_0()
        .h_full();
        let side = compact && self.show_style;
        let padding = if compact { 10. } else { 16. };
        let player_width = (300. * self.scale()).clamp(384., 480.);
        let narrow = !self.expanded
            && f32::from(window.viewport_size().width) * PREVIEW_SHARE - 2. * padding < 440.;
        let player = v_flex()
            .flex_none()
            .w(px(player_width))
            .max_w_full()
            .gap(px(6.))
            .when(self.expanded, |v| {
                v.child(
                    self.button(
                        "restore-preview",
                        self.tr("Back to editor", "بازگشت به ویرایشگر"),
                        false,
                        false,
                    )
                    .icon(IconName::Minimize)
                    .tab_stop(true)
                    .tooltip("Esc")
                    .mb(px(16.))
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_preview(w, cx))),
                )
            })
            .when(loaded, |v| v.child(self.playback(narrow, cx)))
            .when(loaded && self.show_style && !side, |v| {
                v.child(self.inspector(false, cx))
            });
        let stage = h_flex()
            .flex_1()
            .w_full()
            .min_h_0()
            .gap(px(14.))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(picture)
            .when(side, |v| v.child(self.inspector(true, cx)));
        if self.expanded {
            return h_flex()
                .flex_1()
                .p(px(16.))
                .gap(px(24.))
                .when(self.prefs.fa, |v| v.flex_row_reverse())
                .justify_center()
                .child(
                    stage
                        .h_full()
                        .max_w(window.viewport_size().height * (9. / 16.)),
                )
                .child(player);
        }
        v_flex()
            .w(relative(PREVIEW_SHARE))
            .flex_none()
            .items_center()
            .p(px(padding))
            .gap(px(if compact { 6. } else { 10. }))
            .child(stage)
            .when(!loaded, |v| {
                v.child(self.text(
                    self.tr("Sample video • 9:16", "نمونهٔ ویدیو • ۹:۱۶"),
                    14.,
                    colors().soft,
                    340.,
                ))
            })
            .when(loaded, |v| v.child(player))
    }
}
