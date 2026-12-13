use super::{Studio, colors};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{
    Icon, IconName, Sizable, h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};

// Keep hue and saturation even at the black edge of the color field.
#[derive(Clone, Copy)]
struct Hsv {
    hue: f32,
    saturation: f32,
    value: f32,
}

impl Hsv {
    fn from_rgb(color: u32, last_hue: f32) -> Self {
        let rgb = rgb(color);
        let value = rgb.r.max(rgb.g).max(rgb.b);
        let chroma = value - rgb.r.min(rgb.g).min(rgb.b);
        Self {
            hue: if chroma == 0. {
                last_hue
            } else {
                Hsla::from(rgb).h
            },
            saturation: if value == 0. { 0. } else { chroma / value },
            value,
        }
    }

    fn rgb(self) -> u32 {
        let pure = hsla(self.hue, 1., 0.5, 1.).to_rgb();
        let channel =
            |c: f32| (255. * self.value * (1. - self.saturation * (1. - c))).round() as u8;
        u32::from_be_bytes([0, channel(pure.r), channel(pure.g), channel(pure.b)])
    }
}

fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[derive(Clone, Copy)]
enum Target {
    Field,
    Hue,
}

pub(in crate::studio) struct FillPicker {
    selection: Hsv,
    hex: Entity<InputState>,
    pub(in crate::studio) open: bool,
    field: ScrollHandle,
    hue: ScrollHandle,
    drag: Option<Target>,
}

impl FillPicker {
    pub(in crate::studio) fn new(
        window: &mut Window,
        cx: &mut Context<Studio>,
        effect: bool,
    ) -> Self {
        let default = if effect { 0x111018 } else { 0xffffff };
        let hex_default = format!("#{default:06X}");
        let hex = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(hex_default)
                .validate(|text, _| {
                    let digits = text.strip_prefix('#').unwrap_or(text);
                    digits.len() <= 6 && digits.bytes().all(|c| c.is_ascii_hexdigit())
                })
        });
        cx.subscribe_in(
            &hex,
            window,
            move |s, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change if !s.inspector_disabled() => {
                    let picker = if effect {
                        &mut s.effect_color
                    } else {
                        &mut s.fill
                    };
                    if let Some(color) = parse_hex(&input.read(cx).value())
                        && color != picker.color()
                    {
                        picker.selection = Hsv::from_rgb(color, picker.selection.hue);
                        s.refresh_style(cx);
                    }
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    let picker = if effect { &s.effect_color } else { &s.fill };
                    picker.sync_hex(window, cx)
                }
                _ => {}
            },
        )
        .detach();
        Self {
            selection: Hsv::from_rgb(default, 0.),
            hex,
            open: false,
            field: ScrollHandle::new(),
            hue: ScrollHandle::new(),
            drag: None,
        }
    }

    pub(super) fn color(&self) -> u32 {
        self.selection.rgb()
    }

    pub(super) fn set_color(&mut self, color: u32, window: &mut Window, cx: &mut App) {
        self.selection = Hsv::from_rgb(color, self.selection.hue);
        self.sync_hex(window, cx);
    }

    fn sync_hex(&self, window: &mut Window, cx: &mut App) {
        let hex = format!("#{:06X}", self.color());
        if self.hex.read(cx).value().as_str() != hex {
            self.hex
                .update(cx, |input, cx| input.set_value(hex, window, cx));
        }
    }

    pub(in crate::studio) fn editing_hex(&self, window: &Window, cx: &App) -> bool {
        self.hex.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(in crate::studio) fn close(&mut self) {
        self.open = false;
        self.drag = None;
    }

    fn pick(&mut self, target: Target, p: Point<Pixels>) {
        let bounds = match target {
            Target::Field => self.field.bounds(),
            Target::Hue => self.hue.bounds(),
        };
        let x = ((p.x - bounds.left()) / bounds.size.width).clamp(0., 1.);
        match target {
            Target::Field => {
                self.selection.saturation = x;
                self.selection.value =
                    1. - ((p.y - bounds.top()) / bounds.size.height).clamp(0., 1.);
            }
            Target::Hue => self.selection.hue = x,
        }
    }
}

fn gradient(angle: f32, from: Hsla, to: Hsla) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(from, 0.),
        linear_color_stop(to, 1.),
    )
}

fn marker(x: f32, y: f32, color: Hsla) -> Div {
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .ml(px(-7.))
        .mt(px(-7.))
        .size(px(14.))
        .rounded_full()
        .border_2()
        .border_color(white())
        .shadow_md()
        .bg(color)
}

impl Studio {
    pub(super) fn refresh_style(&mut self, cx: &mut Context<Self>) {
        if self.timeline.selected().is_some() || self.playing.is_some() {
            self.preview(cx);
        }
        cx.notify();
    }

    // Only invoke FFmpeg once per gesture. The chip and hex value follow the pointer.
    pub(in crate::studio) fn move_fill(
        &mut self,
        p: Point<Pixels>,
        done: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let effect = self.effect_color.drag.is_some();
        let Some(target) = self.effect_color.drag.or(self.fill.drag) else {
            return;
        };
        if self.inspector_disabled() {
            self.finish_fill(cx);
            return;
        }
        let picker = if effect {
            &mut self.effect_color
        } else {
            &mut self.fill
        };
        picker.pick(target, p);
        picker.sync_hex(window, cx);
        if done {
            self.finish_fill(cx);
        }
        cx.notify();
    }

    pub(in crate::studio) fn finish_fill(&mut self, cx: &mut Context<Self>) {
        let changed = self.effect_color.drag.take().is_some() || self.fill.drag.take().is_some();
        if changed {
            self.refresh_style(cx);
        }
    }

    pub(super) fn fill_picker(&self, cx: &Context<Self>) -> Div {
        self.color_picker(false, cx)
    }

    pub(super) fn effect_picker(&self, cx: &Context<Self>) -> Div {
        self.color_picker(true, cx)
    }

    fn color_picker(&self, effect: bool, cx: &Context<Self>) -> Div {
        let pick = if effect {
            &self.effect_color
        } else {
            &self.fill
        };
        let (toggle_id, hex_id, field_id, hue_id, label) = if effect {
            (
                "effect-color",
                "effect-hex",
                "effect-color-field",
                "effect-color-hue",
                if self.appearance.effect == motarjem::media::Effect::Box {
                    self.tr("Box color", "رنگ کادر")
                } else {
                    self.tr("Outline color", "رنگ دورخط")
                },
            )
        } else {
            (
                "caption-color",
                "caption-hex",
                "color-field",
                "color-hue",
                self.tr("Caption color", "رنگ زیرنویس"),
            )
        };
        let color = pick.color();
        let disabled = self.inspector_disabled();
        let open = pick.open && !disabled;
        let swatch = |value| {
            div()
                .size(px(18.))
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(colors().track))
                .bg(rgb(value))
        };
        let height = px(self.toolbar_button_size() + 4.);
        let toggle = self
            .control(toggle_id)
            .small()
            .px(px(8.))
            .outline()
            .h(height)
            .tab_stop(true)
            .tooltip(label)
            .checked(open)
            .disabled(disabled)
            .child(swatch(color))
            .child(
                Icon::new(if open {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                })
                .small(),
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                let picker = if effect {
                    &mut s.effect_color
                } else {
                    &mut s.fill
                };
                picker.open = !picker.open;
                if picker.open {
                    if effect {
                        s.fill.close();
                    } else {
                        s.effect_color.close();
                    }
                    s.inspector_scroll
                        .scroll_to_item(if effect { 3 } else { 2 });
                }
                cx.notify();
            }));
        // Input::h applies only to multiline editors.
        let input = Styled::h(Input::new(&pick.hex).small(), height).disabled(disabled);
        let row = h_flex()
            .gap(px(6.))
            .when(self.prefs.fa, |v| v.flex_row_reverse())
            .child(toggle)
            .child(div().min_w_0().flex_1().child(if disabled {
                input.into_any_element()
            } else {
                self.access
                    .expose(
                        hex_id,
                        accesskit::Role::TextInput,
                        if effect {
                            self.tr("Effect hex color", "کد رنگ هگز جلوه")
                        } else {
                            self.tr("Hex color", "کد رنگ هگز")
                        },
                        input,
                    )
                    .text_input(pick.hex.clone(), cx)
                    .into_any_element()
            }));
        let panel = v_flex()
            .gap(px(6.))
            .child(self.inspector_label(label))
            .child(row);
        if !open {
            return panel;
        }

        let start = |target| {
            cx.listener(move |s, e: &MouseDownEvent, window, cx| {
                window.prevent_default();
                let picker = if effect {
                    &mut s.effect_color
                } else {
                    &mut s.fill
                };
                picker.drag = Some(target);
                s.move_fill(e.position, false, window, cx);
            })
        };
        let hsv = pick.selection;
        let hue = |h| hsla(h, 1., 0.5, 1.);
        let field = div()
            .id(field_id)
            .relative()
            .track_scroll(&pick.field)
            .h(px(148.))
            .rounded_md()
            .cursor(CursorStyle::Crosshair)
            .bg(gradient(90., white(), hue(hsv.hue)))
            .child(
                div()
                    .size_full()
                    .rounded_md()
                    .bg(gradient(180., transparent_black(), black())),
            )
            .child(marker(hsv.saturation, 1. - hsv.value, rgb(color).into()))
            .on_mouse_down(MouseButton::Left, start(Target::Field));
        let strip = h_flex()
            .id(hue_id)
            .relative()
            .track_scroll(&pick.hue)
            .flex_1()
            .h(px(14.))
            .cursor(CursorStyle::Crosshair)
            .child(
                h_flex()
                    .size_full()
                    .rounded_full()
                    .overflow_hidden()
                    .children((0..6).map(|i| {
                        // Overlap adjacent segments to hide subpixel seams at fractional widths.
                        div()
                            .flex_1()
                            .h_full()
                            .mr(px(if i == 5 { 0. } else { -1. }))
                            .bg(gradient(90., hue(i as f32 / 6.), hue((i + 1) as f32 / 6.)))
                    })),
            )
            .child(marker(hsv.hue, 0.5, hue(hsv.hue)))
            .on_mouse_down(MouseButton::Left, start(Target::Hue));
        let controls = h_flex().child(strip);
        let mut presets = h_flex().gap(px(5.)).justify_end();
        for (id, effect_id, name, value) in [
            ("white", "effect-white", self.tr("White", "سفید"), 0xffffff),
            ("gold", "effect-gold", self.tr("Gold", "طلایی"), 0xffde45),
            ("mint", "effect-mint", self.tr("Mint", "نعنایی"), 0x60dfcd),
        ] {
            let id = if effect { effect_id } else { id };
            presets = presets.child(
                self.tool(id, name, color == value, cx)
                    .checked(color == value)
                    .child(swatch(value))
                    .on_click(cx.listener(move |s, _, window, cx| {
                        let picker = if effect {
                            &mut s.effect_color
                        } else {
                            &mut s.fill
                        };
                        picker.set_color(value, window, cx);
                        s.refresh_style(cx);
                    })),
            );
        }
        panel.child(field).child(controls).child(presets)
    }
}

#[cfg(test)]
impl FillPicker {
    pub(in crate::studio) fn check_field(&mut self, window: &mut Window, cx: &mut App) {
        let field = self.field.bounds();
        let hue = self.hue.bounds();
        assert!(field.size.width > px(180.) && hue.size.width > px(100.));
        self.pick(Target::Hue, hue.center());
        self.pick(Target::Field, field.top_right());
        self.sync_hex(window, cx);
        assert_eq!(self.hex.read(cx).value().as_str(), "#00FFFF");
        self.pick(Target::Field, field.origin);
        self.sync_hex(window, cx);
        assert_eq!(self.color(), 0xffffff);
    }
}

#[cfg(test)]
mod tests {
    use super::{Hsv, parse_hex};

    #[test]
    fn round_trip_hex_and_preserve_hue_on_gray() {
        for rgb in [
            0, 0xffffff, 0xffde45, 0x123abc, 0xfefffe, 0x010002, 0xff0000, 0x00ffff,
        ] {
            assert_eq!(Hsv::from_rgb(rgb, 0.).rgb(), rgb);
        }
        assert_eq!(Hsv::from_rgb(0x777777, 0.6).hue, 0.6);
        assert_eq!(parse_hex("a21b0F"), Some(0xa21b0f));
        assert_eq!(parse_hex("#000000"), Some(0));
        for invalid in ["#123", "##123456", "12345678", "ffgg00", "+12345"] {
            assert_eq!(parse_hex(invalid), None);
        }
    }
}
