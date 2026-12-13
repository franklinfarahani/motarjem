use crate::studio::{Source, Studio, windows::palette::colors};
use gpui::*;
use gpui_component::{h_flex, v_flex};

impl Studio {
    fn picture(&self, needs_tools: bool, height: f32, cx: &Context<Self>) -> Div {
        let width = height * 9. / 16.;
        let mut screen = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .overflow_hidden()
            .rounded_xl()
            .bg(rgb(colors().secondary))
            .flex()
            .items_center()
            .justify_center();
        if let Some(frame) = self.frame.clone() {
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

    pub(super) fn screen(
        &mut self,
        window: &Window,
        needs_tools: bool,
        max_width: f32,
        height: f32,
        cx: &Context<Self>,
    ) -> (Div, f32) {
        let compact = f32::from(window.viewport_size().height) < 560. + 155. * self.scale();
        let padding = if compact || max_width < 360. {
            10.
        } else {
            super::WINDOW_INSET
        };
        let gap = if compact { 6. } else { 10. };
        let controls = self.playback_min_size(window);
        let room = (height - 2. * padding - gap - controls.height).max(0.);
        let limit = (max_width - 2. * padding).max(0.);
        let frame = (room * 9. / 16.).min(limit);
        let width = frame.max(controls.width).min(limit) + 2. * padding;
        #[cfg(test)]
        {
            self.preview_size = size(px(frame), px(frame * 16. / 9.));
        }
        let pane = v_flex()
            .w(px(width))
            .flex_none()
            .items_center()
            .p(px(padding))
            .gap(px(gap))
            .child(h_flex().flex_1().justify_center().child(self.picture(
                needs_tools,
                frame * 16. / 9.,
                cx,
            )))
            .child(self.playback(cx));
        (pane, width)
    }
}
