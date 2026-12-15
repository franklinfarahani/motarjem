use super::CachedLine;
use crate::studio::{
    Studio, release_image,
    windows::{accessibility, palette::colors},
};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{Icon, Sizable, button::*, h_flex, scroll::ScrollableElement, v_flex};
use motarjem::media::clock;

impl Studio {
    pub(in crate::studio) fn refresh_line(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(line) = self.lines.remove(&index) {
            release_image(line.image, cx);
        }
        self.transcript_scroll
            .splice_focusable(index..index + 1, [Some(self.row_focus[index].clone())]);
    }

    pub(in crate::studio) fn clear_line_images(&mut self, cx: &mut Context<Self>) {
        for (_, line) in self.lines.drain() {
            release_image(line.image, cx);
        }
    }

    pub(in crate::studio) fn refresh_lines(&mut self, cx: &mut Context<Self>) {
        self.clear_line_images(cx);
        self.row_focus
            .resize_with(self.cues.len(), || cx.focus_handle().tab_stop(false));
        let scroll = &self.transcript_scroll;
        let top = scroll.logical_scroll_top();
        scroll.splice_focusable(
            0..scroll.item_count(),
            self.row_focus.iter().cloned().map(Some),
        );
        if top.item_ix < self.cues.len() {
            scroll.scroll_to(ListOffset {
                item_ix: top.item_ix,
                offset_in_item: px(0.),
            });
        }
    }

    pub(in crate::studio) fn reveal_cue(&self, i: usize) {
        let scroll = &self.transcript_scroll;
        // Unmeasured rows have no pixel offset yet. Anchor to the logical
        // item when jumping to a distant cue or changing the wrap width.
        if scroll.bounds_for_item(i).is_some() {
            scroll.scroll_to_reveal_item(i);
        } else {
            scroll.scroll_to(ListOffset {
                item_ix: i,
                offset_in_item: px(0.),
            });
        }
    }

    pub(in crate::studio) fn click_cue(
        &mut self,
        i: usize,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if clicks == 2 {
            self.edit(i, window, cx);
        } else {
            self.seek(self.cues[i].start, cx);
        }
    }

    fn cue_row(&mut self, i: usize, cx: &Context<Self>) -> AnyElement {
        let cue = &self.cues[i];
        let display_text = if self.appearance.persian_digits {
            motarjem::media::persian_digits(&cue.text)
        } else {
            cue.text.clone()
        };
        let scale = self.scale();
        let cached = self.lines.entry(i).or_insert_with(|| {
            let (image, height) =
                self.typesetter
                    .borrow_mut()
                    .line(&display_text, scale, self.line_width);
            CachedLine {
                image,
                height,
                used: true,
            }
        });
        cached.used = true;
        let (line, h) = (cached.image.clone(), cached.height);
        let active = self.timeline.selected() == Some(i);
        let (outline, stroke) = colors().cue_border(active);
        let time = cue.start;
        let edit = self.tr("Edit caption", "ویرایش زیرنویس");
        // Keep the action mounted for Tab and UI Automation, with no layout
        // shift as the pointer or playhead moves between rows.
        let pencil = self
            .control(("edit", i))
            .tooltip(edit)
            .describe(&format!("{} • {}", self.number(&clock(time)), display_text))
            .icon(
                Icon::default()
                    .path("pencil.svg")
                    .text_color(rgb(colors().ink)),
            )
            .small()
            .custom(
                ButtonCustomVariant::new(cx)
                    .hover(rgb(colors().hover(false)).into())
                    .active(rgb(colors().pressed(false)).into()),
            )
            .when(!active, |b| {
                b.opacity(0.)
                    .group_hover("cue-row", |v| v.opacity(1.))
                    .focus(|v| v.opacity(1.).border_color(rgb(colors().focus)))
            })
            .disabled(self.busy)
            .on_click(cx.listener(move |s, _, window, cx| {
                cx.stop_propagation();
                s.edit(i, window, cx);
            }));
        div()
            .pb(px(8.))
            .pr(px(16.))
            .w_full()
            .child(
                v_flex()
                    .id(("cue", i))
                    .group("cue-row")
                    .track_focus(&self.row_focus[i])
                    .flex_none()
                    // Keep row measurements stable as playback moves the thicker outline.
                    .px(px(13. - stroke))
                    .py(px(9. - stroke))
                    .rounded_lg()
                    .gap(px(2.))
                    .border(px(stroke))
                    .border_color(rgb(outline))
                    .bg(rgb(if active {
                        colors().active_row()
                    } else {
                        colors().canvas
                    }))
                    .cursor_pointer()
                    .hover(|v| v.bg(rgb(colors().hover(false))))
                    .on_click(cx.listener(move |s, event: &ClickEvent, window, cx| {
                        s.click_cue(i, event.click_count(), window, cx);
                    }))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13. * self.scale()))
                                    .text_color(rgb(if active {
                                        colors().focus
                                    } else {
                                        colors().soft
                                    }))
                                    .child(self.number(&format!(
                                        "{}  –  {}",
                                        clock(time),
                                        clock(cue.end)
                                    ))),
                            )
                            .child(pencil),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .when(cue.text.is_empty(), |v| {
                                v.child(self.text(
                                    self.tr("Hidden", "پنهان"),
                                    14.,
                                    colors().soft,
                                    100.,
                                ))
                            })
                            .when(!cue.text.is_empty(), |v| {
                                v.child(
                                    img(line)
                                        .w(px(self.line_width as f32))
                                        .max_w_full()
                                        .h(px(h))
                                        .object_fit(ObjectFit::Contain),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn transcript(&self, toggle: accessibility::Control, cx: &Context<Self>) -> Div {
        let studio = cx.entity();
        let list = list(self.transcript_scroll.clone(), move |i, _, cx| {
            studio.update(cx, |s, cx| s.cue_row(i, cx))
        })
        .flex_1()
        .min_h_0()
        .w_full();
        v_flex()
            .flex_1()
            .min_h_0()
            .gap(px(8.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .flex_wrap()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(self.text(self.tr("Captions", "زیرنویس‌ها"), 17., colors().ink, 180.))
                    .child(
                        div()
                            .text_color(rgb(colors().soft))
                            .child(self.number(&self.cues.len().to_string())),
                    )
                    .child(div().flex_1())
                    .child(toggle)
                    .child(
                        self.button("srt", self.tr("Save SRT", "ذخیرهٔ SRT"), false, self.busy)
                            .small()
                            .outline()
                            .tooltip(self.tr(
                                "Save only the caption text and timing in a separate file.",
                                "ذخیرهٔ متن و زمان نمایش زیرنویس‌ها در فایلی جداگانه",
                            ))
                            .on_click(cx.listener(|s, _, w, cx| s.save(true, w, cx))),
                    ),
            )
            .child(
                v_flex()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&self.transcript_scroll),
            )
    }
}
