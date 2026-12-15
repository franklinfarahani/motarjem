use super::{Studio, colors};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{Icon, IconName, h_flex, v_flex};
use motarjem::media::{Alignment, Appearance, Effect};

#[derive(Clone, Copy)]
enum Preset {
    Classic,
    Gold,
    Cinema,
    Minimal,
}

impl Preset {
    // Presets change the look without replacing typography choices such as
    // the font family, italics, numeral conversion or line layout.
    fn apply(self, current: Appearance) -> (u32, Appearance) {
        let classic = Appearance {
            italic: current.italic,
            persian_digits: current.persian_digits,
            alignment: current.alignment,
            max_width: current.max_width,
            opacity: current.opacity,
            ..Appearance::default()
        };
        match self {
            Self::Classic => (0xffffff, classic),
            Self::Gold => (
                0xffde45,
                Appearance {
                    size: 132,
                    effect_color: 0x0b0a10,
                    outline: 8,
                    shadow: 4,
                    ..classic
                },
            ),
            Self::Cinema => (
                0xffffff,
                Appearance {
                    size: 116,
                    effect: Effect::Box,
                    opacity: 82,
                    outline: current.outline,
                    shadow: 0,
                    ..classic
                },
            ),
            Self::Minimal => (
                0xf6f6f7,
                Appearance {
                    size: 114,
                    bold: false,
                    effect: Effect::None,
                    outline: current.outline,
                    shadow: 5,
                    ..classic
                },
            ),
        }
    }
}

impl Studio {
    pub(super) fn current_appearance(&self) -> Appearance {
        Appearance {
            effect_color: self.effect_color.color(),
            ..self.appearance
        }
    }

    pub(super) fn presets(&self, width: f32, cx: &Context<Self>) -> Div {
        let current = self.current_appearance();
        // Keep both the sample and the name on one line in the narrowest pane.
        let card_scale = self.scale().min(1.25) / self.scale();
        let card = |id, label, preset: Preset| {
            let (fill, style) = preset.apply(current);
            let active = current == style && self.fill.color() == fill;
            let boxed = style.effect == Effect::Box;
            let sample_size = style.size as f32 / 9.5 * card_scale;
            let sample = div()
                .flex()
                .justify_center()
                .rounded(px(4.))
                .relative()
                .px(px(4.))
                .when(boxed, |v| v.bg(rgb(style.effect_color)))
                .when(style.shadow > 0, |v| {
                    v.child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .left(px(4.))
                            .opacity(0.75)
                            .child(self.text("متن نمونه", sample_size, 0x000000, 86.)),
                    )
                })
                .when(style.effect == Effect::Outline, |v| {
                    let stroke = style.outline as f32 / 7.;
                    v.children(
                        [(-stroke, 0.), (stroke, 0.), (0., -stroke), (0., stroke)].map(|(x, y)| {
                            div()
                                .absolute()
                                .top(px(y))
                                .left(px(4. + x))
                                .child(self.text("متن نمونه", sample_size, style.effect_color, 86.))
                        }),
                    )
                })
                .child(self.text("متن نمونه", sample_size, fill, 86.));
            self.tool(id, label, active, cx)
                .checked(active)
                .flex_1()
                .min_w_0()
                .h(px(58. * self.scale().clamp(1., 1.3)))
                .child(
                    v_flex()
                        .items_center()
                        .gap(px(3.))
                        .child(
                            h_flex()
                                .justify_center()
                                .rounded(px(5.))
                                .w(px(width / 2. - 30.))
                                .h(px(28. * self.scale().clamp(1., 1.25)))
                                .bg(linear_gradient(
                                    120.,
                                    linear_color_stop(rgb(0x3a424e), 0.),
                                    linear_color_stop(rgb(0x939ba5), 1.),
                                ))
                                .child(sample),
                        )
                        .child(self.text(
                            label,
                            11. * card_scale,
                            if active {
                                colors().on_selected
                            } else {
                                colors().soft
                            },
                            96.,
                        )),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.appearance = style;
                    s.fill.set_color(fill, w, cx);
                    s.effect_color.set_color(style.effect_color, w, cx);
                    if style.effect == Effect::None {
                        s.effect_color.close();
                    }
                    s.refresh_style(cx);
                }))
        };
        let row = || {
            h_flex()
                .gap(px(6.))
                .when(self.prefs.fa, |v| v.flex_row_reverse())
        };
        v_flex()
            .gap(px(6.))
            .child(
                row()
                    .child(card(
                        "preset-classic",
                        self.tr("Classic", "کلاسیک"),
                        Preset::Classic,
                    ))
                    .child(card(
                        "preset-gold",
                        self.tr("Gold Pop", "طلایی برجسته"),
                        Preset::Gold,
                    )),
            )
            .child(
                row()
                    .child(card(
                        "preset-cinema",
                        self.tr("Cinema Box", "کادر تیره"),
                        Preset::Cinema,
                    ))
                    .child(card(
                        "preset-minimal",
                        self.tr("Minimal", "ساده"),
                        Preset::Minimal,
                    )),
            )
    }

    pub(super) fn typography(&self, cx: &Context<Self>) -> Div {
        let a = self.appearance;
        let step = |id, tip, icon, size| {
            self.tool(id, tip, false, cx)
                .icon(icon)
                .disabled(self.inspector_disabled() || a.size == size)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.appearance.size = size;
                    s.refresh_style(cx);
                }))
        };
        let size_text = self.number(&a.size.to_string());
        let size = self
            .segment()
            .flex_1()
            .child(step(
                "size-minus",
                self.tr("Smaller text", "کوچک‌تر کردن متن"),
                IconName::Minus,
                (a.size - 6).max(72),
            ))
            .child(
                h_flex()
                    .flex_1()
                    .justify_center()
                    .gap(px(4.))
                    .text_size(px(12. * self.scale().min(1.25)))
                    .when(self.prefs.zoom <= 110, |v| {
                        v.child(div().text_color(rgb(colors().soft)).child("Aa"))
                    })
                    .child(self.access.expose(
                        "caption-size",
                        accesskit::Role::Label,
                        &size_text,
                        div().child(size_text.clone()),
                    )),
            )
            .child(step(
                "size-plus",
                self.tr("Larger text", "بزرگ‌تر کردن متن"),
                IconName::Plus,
                (a.size + 6).min(180),
            ));
        let emphasis = self
            .segment()
            .child(
                self.tool("bold", self.tr("Bold", "ضخیم"), a.bold, cx)
                    .checked(a.bold)
                    .child(div().font_weight(FontWeight::BOLD).child("B"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.appearance.bold = !s.appearance.bold;
                        s.refresh_style(cx);
                    })),
            )
            .child(
                self.tool("italic", self.tr("Italic", "مورب"), a.italic, cx)
                    .checked(a.italic)
                    .child(div().italic().child("I"))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.appearance.italic = !s.appearance.italic;
                        s.refresh_style(cx);
                    })),
            );
        h_flex()
            .gap(px(6.))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(size)
            .child(emphasis)
    }

    pub(super) fn digits_toggle(&self, width: f32, cx: &Context<Self>) -> Div {
        let on = self.appearance.persian_digits;
        let label = self.tr("Persian numerals (۱۲۳)", "اعداد فارسی (۱۲۳)");
        let switch = h_flex()
            .w(px(32.))
            .h(px(18.))
            .px(px(3.))
            .rounded_full()
            .bg(rgb(if on { colors().primary } else { colors().track }))
            .when(on != self.prefs.fa, |v| v.justify_end())
            .child(
                div()
                    .size(px(12.))
                    .rounded_full()
                    .bg(rgb(colors().on_primary)),
            );
        h_flex().w_full().child(
            self.tool("persian-digits", label, false, cx)
                .checked(on)
                .flex_1()
                .h_auto()
                .py(px(4.))
                .child(
                    h_flex()
                        .w(px(width - 48.))
                        .justify_between()
                        .when(self.prefs.fa, |v| v.flex_row_reverse())
                        .child(self.text(label, 12., colors().ink, 166.))
                        .child(switch),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.appearance.persian_digits = !s.appearance.persian_digits;
                    s.refresh_lines(cx);
                    s.refresh_style(cx);
                })),
        )
    }

    pub(super) fn effects(&self, cx: &Context<Self>) -> Div {
        let mut modes = self.segment().when(self.prefs.fa, |v| v.flex_row_reverse());
        for (id, label, mode) in [
            ("outline", self.tr("Outline", "دورخط"), Effect::Outline),
            ("box", self.tr("Box", "کادر"), Effect::Box),
            ("none", self.tr("None", "ساده"), Effect::None),
        ] {
            let active = self.appearance.effect == mode;
            modes = modes.child(
                self.tool(id, label, active, cx)
                    .checked(active)
                    .flex_1()
                    .child(self.text(
                        label,
                        12_f32.min(15. / self.scale()),
                        if active {
                            colors().on_selected
                        } else {
                            colors().ink
                        },
                        66.,
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.appearance.effect = mode;
                        if mode == Effect::None {
                            s.effect_color.close();
                        }
                        s.refresh_style(cx);
                    })),
            );
        }
        let mut panel = v_flex().gap(px(9.)).child(modes);
        if self.appearance.effect != Effect::None {
            panel = panel.child(self.effect_picker(cx)).child(
                if self.appearance.effect == Effect::Box {
                    self.sliders
                        .opacity
                        .row(self, self.tr("Box opacity", "شفافیت کادر"), "%", cx)
                } else {
                    self.sliders.outline.row(
                        self,
                        self.tr("Stroke width", "ضخامت دورخط"),
                        " px",
                        cx,
                    )
                },
            );
        }
        panel.child(
            self.sliders
                .shadow
                .row(self, self.tr("Drop shadow", "سایه"), " px", cx),
        )
    }

    pub(super) fn text_layout(&self, cx: &Context<Self>) -> Div {
        let mut buttons = self.segment();
        for (id, tip, alignment) in [
            (
                "align-right.svg",
                self.tr("Align right", "راست‌چین"),
                Alignment::Right,
            ),
            (
                "align-center.svg",
                self.tr("Align center", "وسط‌چین"),
                Alignment::Center,
            ),
            (
                "align-left.svg",
                self.tr("Align left", "چپ‌چین"),
                Alignment::Left,
            ),
        ] {
            let active = self.appearance.alignment == alignment;
            buttons = buttons.child(
                self.tool(id, tip, active, cx)
                    .checked(active)
                    .flex_1()
                    .icon(Icon::default().path(id))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.appearance.alignment = alignment;
                        s.refresh_style(cx);
                    })),
            );
        }
        v_flex()
            .gap(px(8.))
            .child(self.inspector_label(self.tr("Text alignment", "تراز متن")))
            .child(buttons)
            .child(self.sliders.width.row(
                self,
                self.tr("Max line width", "حداکثر عرض خط"),
                "%",
                cx,
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Alignment, Appearance, Effect, Preset};

    #[test]
    fn presets_preserve_independent_choices_and_restore_classic() {
        let user = Appearance {
            italic: true,
            persian_digits: false,
            alignment: Alignment::Right,
            max_width: 65,
            ..Appearance::default()
        };
        let (fill, gold) = Preset::Gold.apply(user);
        assert_eq!(
            (fill, gold.size, gold.outline, gold.shadow),
            (0xffde45, 132, 8, 4)
        );
        let (_, cinema) = Preset::Cinema.apply(gold);
        assert_eq!(
            (cinema.effect, cinema.opacity, cinema.shadow),
            (Effect::Box, 82, 0)
        );
        assert_eq!(cinema.outline, gold.outline);
        let (_, minimal) = Preset::Minimal.apply(cinema);
        assert_eq!(minimal.outline, gold.outline);
        assert_eq!(
            (minimal.effect, minimal.bold, minimal.shadow),
            (Effect::None, false, 5)
        );
        assert_eq!(Preset::Classic.apply(minimal), (0xffffff, user));
    }
}
