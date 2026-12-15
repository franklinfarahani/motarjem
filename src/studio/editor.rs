//! Edit one cue while keeping placement shared across all captions.

mod draft;
mod input;
pub(super) mod inspector;

use super::{Status, Studio, windows::palette::colors};
use draft::CaptionDraft;
pub(super) use draft::Change;
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{button::ButtonVariants, h_flex, v_flex};
pub(super) use input::{CaptionInput, Changed, InputContent, SearchInput, ShapedInput};
use motarjem::media::clock;
use std::time::Duration;

impl Studio {
    pub(super) fn edit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.cancel_drag(cx);
        self.stop();
        self.timeline.select_cue(index, &self.cues);
        let draft = CaptionDraft::new(index, &self.cues, &self.prefs);
        let input = cx.new(|cx| CaptionInput::new(draft, cx));
        cx.subscribe(&input, |s, _, _: &Changed, cx| {
            s.pending_preview = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(350))
                    .await;
                let _ = this.update(cx, |s, cx| {
                    if s.draft.is_some() {
                        s.preview(cx);
                    }
                });
            }));
        })
        .detach();
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        window.focus(&input.read(cx).focus);
        self.draft = Some(input);
        self.busy = true;
        self.status(Status(
            "Clear the text to hide this caption.",
            "برای پنهان کردن زیرنویس، متن را پاک کنید.",
        ));
        self.preview(cx);
    }

    pub(super) fn position_saved(&mut self) {
        self.status(Status(
            "Position saved for all captions.",
            "موقعیت همهٔ زیرنویس‌ها ذخیره شد.",
        ));
    }

    pub(super) fn finish_edit(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(input) = self.draft.clone() else {
            return;
        };
        self.cancel_drag(cx);
        let draft = &input.read(cx).draft;
        let index = draft.index;
        let change = if apply {
            match draft.apply(&mut self.cues, &mut self.prefs, &self.db) {
                Ok(change) => change,
                Err(error) => {
                    self.position_error(error);
                    cx.notify();
                    return;
                }
            }
        } else {
            Change::Unchanged
        };
        self.draft = None;
        self.pending_preview = None;
        self.busy = false;
        input.update(cx, |input, cx| input.release(cx));
        if change == Change::Text {
            self.refresh_line(index, cx);
            self.edited = true;
            self.status(Status(
                "Caption updated. Export MP4 or save SRT to keep your edits.",
                "زیرنویس ویرایش شد. برای حفظ تغییرات، فایل MP4 یا SRT ذخیره کنید.",
            ));
        } else if change == Change::PositionOnly {
            self.position_saved();
        } else {
            self.ready();
        }
        self.preview(cx);
        cx.notify();
    }

    pub(super) fn edit_shortcut(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(input) = &self.draft else {
            return false;
        };
        if input.read(cx).marked.is_some() {
            return false;
        }
        match e.keystroke.key.as_str() {
            "escape" => self.finish_edit(false, cx),
            "enter" if e.keystroke.modifiers.control => self.finish_edit(true, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn editing(&self, input: Entity<CaptionInput>, cx: &Context<Self>) -> Div {
        let draft = &input.read(cx).draft;
        let cue = &draft.cue;
        let warning = self.caption_warning();
        let position_changed = draft.moved(&self.prefs);
        v_flex()
            .flex_1()
            .min_w_0()
            .bg(rgb(colors().panel))
            .p(px(20.))
            .gap(px(14.))
            .child(
                h_flex()
                    .justify_between()
                    .flex_wrap()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(self.text(
                        self.tr("Edit caption", "ویرایش زیرنویس"),
                        18.,
                        colors().ink,
                        250.,
                    ))
                    .child(
                        div().text_sm().text_color(rgb(colors().soft)).child(
                            self.number(&format!("{} – {}", clock(cue.start), clock(cue.end))),
                        ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .bg(rgb(colors().canvas))
                    .rounded_lg()
                    .border_1()
                    .border_color(rgb(if warning.is_some() {
                        colors().warning
                    } else {
                        colors().accent
                    }))
                    .p(px(12.))
                    .child(
                        self.access
                            .expose(
                                "caption",
                                accesskit::Role::MultilineTextInput,
                                self.tr("Caption text", "متن زیرنویس"),
                                input.clone(),
                            )
                            .shaped_input(input, cx),
                    ),
            )
            .when_some(warning, |v, message| {
                v.child(
                    self.access
                        .expose(
                            "caption-warning",
                            accesskit::Role::Status,
                            message,
                            h_flex()
                                .when(self.prefs.fa, |v| v.justify_end())
                                .child(self.text(message, 14., colors().warning, 460.)),
                        )
                        .live(false),
                )
            })
            .child(
                h_flex()
                    .when(self.prefs.fa, |v| v.justify_end())
                    .child(self.text(
                        if position_changed {
                            self.tr(
                                "Apply saves this position for all captions.",
                                "با «اعمال»، این موقعیت برای همهٔ زیرنویس‌ها ذخیره می‌شود.",
                            )
                        } else {
                            self.tr(
                                "Moving this caption moves them all.",
                                "با جابه‌جایی این زیرنویس، همهٔ زیرنویس‌ها جابه‌جا می‌شوند.",
                            )
                        },
                        14.,
                        if position_changed {
                            colors().accent
                        } else {
                            colors().soft
                        },
                        460.,
                    )),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .when(self.prefs.fa, |v| v.flex_row_reverse())
                    .child(
                        self.button("cancel-edit", self.tr("Cancel", "لغو"), false, false)
                            .ghost()
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.finish_edit(false, cx);
                                if s.draft.is_none() {
                                    w.focus(&s.focus)
                                }
                            })),
                    )
                    .child(
                        self.button("apply-edit", self.tr("Apply", "اعمال"), true, false)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.finish_edit(true, cx);
                                if s.draft.is_none() {
                                    w.focus(&s.focus)
                                }
                            })),
                    ),
            )
    }
}
