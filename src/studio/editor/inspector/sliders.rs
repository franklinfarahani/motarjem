use super::{Studio, colors};
use gpui::{prelude::FluentBuilder, *};
use gpui_component::{h_flex, v_flex};
use motarjem::media::Appearance;
use std::{ops::RangeInclusive, time::Duration};

pub(in crate::studio) struct Sliders {
    pub(super) outline: Adjustment,
    pub(super) opacity: Adjustment,
    pub(super) shadow: Adjustment,
    pub(super) width: Adjustment,
    // Keep the initial grab offset so pressing the thumb never jumps a step.
    drag: Option<(Slider, Pixels)>,
}

impl Sliders {
    pub(in crate::studio) fn new(cx: &mut Context<Studio>) -> Self {
        Self {
            outline: Adjustment::new("stroke-width", 0..=12, |a| &mut a.outline, cx),
            opacity: Adjustment::new("box-opacity", 15..=100, |a| &mut a.opacity, cx),
            shadow: Adjustment::new("drop-shadow", 0..=8, |a| &mut a.shadow, cx),
            width: Adjustment::new("max-width", 45..=92, |a| &mut a.max_width, cx),
            drag: None,
        }
    }

    #[cfg(test)]
    pub(in crate::studio) fn check_edges(&self, panel: Bounds<Pixels>, scale: f32) {
        let inset = px(14. + 9.5 * scale.clamp(1., 1.25));
        for slider in [&self.outline, &self.shadow, &self.width] {
            let travel = slider.track.bounds();
            assert!(
                (travel.left() - panel.left() - inset).abs() <= px(1.),
                "{}",
                slider.id
            );
            assert!(
                (panel.right() - travel.right() - inset).abs() <= px(1.),
                "{}",
                slider.id
            );
        }
    }

    pub(in crate::studio) fn cancel_drag(&mut self, cx: &mut Context<Studio>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }
}

#[derive(Clone)]
pub(super) struct Adjustment {
    id: &'static str,
    range: RangeInclusive<u8>,
    field: fn(&mut Appearance) -> &mut u8,
    track: ScrollHandle,
    focus: FocusHandle,
}

#[derive(Clone)]
enum Slider {
    Appearance(Adjustment),
    Playback(u64),
}

impl Studio {
    pub(in crate::studio) fn playback_position(&self) -> u64 {
        match &self.sliders.drag {
            Some((Slider::Playback(time), _)) => *time,
            _ => self.timeline.position(),
        }
    }

    pub(in crate::studio) fn move_slider(&mut self, x: Pixels, done: bool, cx: &mut Context<Self>) {
        let Some((mut target, grab)) = self.sliders.drag.take() else {
            return;
        };
        let bounds = match &target {
            Slider::Appearance(slider) => slider.track.bounds(),
            Slider::Playback(_) => self.seek_track.bounds(),
        };
        if bounds.size.width <= px(0.) {
            return;
        }
        let fraction = ((x - grab - bounds.left()) / bounds.size.width).clamp(0., 1.);
        match &mut target {
            Slider::Appearance(slider) => {
                if self.inspector_disabled() {
                    return;
                }
                let min = *slider.range.start();
                let span = slider.range.end() - min;
                slider.set(self, min + (fraction * span as f32).round() as u8, cx);
            }
            Slider::Playback(time) => {
                // Update the thumb and clock while dragging. Restart the decoder only on release.
                *time = (f64::from(fraction) * self.timeline.duration() as f64).round() as u64;
                if done {
                    self.seek(*time, cx);
                }
                cx.notify();
            }
        }
        if !done {
            self.sliders.drag = Some((target, grab));
        }
    }

    pub(super) fn seek_bar(&self, cx: &Context<Self>) -> Stateful<Div> {
        let time = self.playback_position();
        let fraction = time as f32 / self.timeline.duration().max(1) as f32;
        self.slider(Slider::Playback(time), fraction.clamp(0., 1.), cx)
    }

    pub(super) fn slider_height(&self) -> f32 {
        30. * self.scale().clamp(1., 1.25)
    }

    fn slider(&self, target: Slider, fraction: f32, cx: &Context<Self>) -> Stateful<Div> {
        let (id, track, focus, disabled) = match &target {
            Slider::Appearance(a) => (a.id, &a.track, &a.focus, self.inspector_disabled()),
            Slider::Playback(_) => (
                "seek",
                &self.seek_track,
                &self.seek_focus,
                self.busy || self.timeline.duration() == 0,
            ),
        };
        let scale = self.scale().clamp(1., 1.25);
        let diameter = px(19. * scale);
        let rail = rail(track, focus, fraction, scale, diameter, disabled);
        let focus = focus.clone();
        let track = track.clone();
        h_flex()
            .id(id)
            .h(px(self.slider_height()))
            .when(!disabled, |v| {
                v.cursor_pointer().on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                        w.prevent_default();
                        w.focus(&focus);
                        let bounds = track.bounds();
                        let dx = e.position.x - (bounds.left() + bounds.size.width * fraction);
                        let grab = if dx.abs() <= diameter / 2. {
                            dx
                        } else {
                            px(0.)
                        };
                        s.sliders.drag = Some((target.clone(), grab));
                        s.move_slider(e.position.x, false, cx);
                    }),
                )
            })
            .when(disabled, |v| v.opacity(0.55))
            .child(rail)
    }
}

impl Adjustment {
    fn new(
        id: &'static str,
        range: RangeInclusive<u8>,
        field: fn(&mut Appearance) -> &mut u8,
        cx: &mut Context<Studio>,
    ) -> Self {
        Self {
            id,
            range,
            field,
            track: ScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
        }
    }

    fn set(&self, studio: &mut Studio, next: u8, cx: &mut Context<Studio>) {
        if studio.inspector_disabled() {
            return;
        }
        let next = next.clamp(*self.range.start(), *self.range.end());
        let current = (self.field)(&mut studio.appearance);
        if *current == next {
            return;
        }
        *current = next;
        cx.notify();
        // A drag can emit dozens of changes. Render the last one after a brief pause.
        let revision = studio.revision;
        studio.pending_preview = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |s, cx| {
                // A modal dialog can make the studio busy without invalidating this change.
                if s.revision == revision {
                    s.preview(cx);
                }
            });
        }));
    }
}

// The track and thumb scale together, independently of the pointer target.
fn rail(
    track: &ScrollHandle,
    focus: &FocusHandle,
    fraction: f32,
    scale: f32,
    diameter: Pixels,
    disabled: bool,
) -> Div {
    let p = colors();
    let height = px(7. * scale);
    let ring = diameter + px(8.);
    let fill = div()
        .h_full()
        .w(relative(fraction))
        .rounded_full()
        .bg(rgb(p.accent))
        .when(!p.contrast, |v| v.border_t_1().border_color(rgb(p.rim)));
    let thumb = h_flex()
        .id("thumb")
        .absolute()
        .left(relative(fraction))
        .ml(-ring / 2.)
        .top((height - ring) / 2.)
        .size(ring)
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(transparent_black())
        .when(!disabled, |v| {
            v.track_focus(focus)
                .focus(|v| v.border_color(rgb(p.accent)).bg(rgb(p.panel)))
        })
        .child(
            div()
                .size(diameter)
                .rounded_full()
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.accent))
                .when(!p.contrast, |v| v.shadow_sm())
                .when(!disabled, |v| v.hover(|v| v.bg(rgb(p.selected)))),
        );
    div()
        .relative()
        .w_full()
        .h(height)
        .rounded_full()
        .bg(rgb(p.secondary))
        .child(
            div()
                .absolute()
                .size_full()
                .rounded_full()
                .border_1()
                .border_color(rgb(p.edge)),
        )
        .child(fill)
        // Only the thumb's center travels inside the endpoints. Paint the
        // rail edge to edge, including the space under the thumb.
        .child(
            div()
                .id("travel")
                .track_scroll(track)
                .absolute()
                .top_0()
                .left(diameter / 2.)
                .right(diameter / 2.)
                .h_full()
                .child(thumb),
        )
}

impl Adjustment {
    pub(super) fn row(
        &self,
        studio: &Studio,
        label: &'static str,
        unit: &str,
        cx: &Context<Studio>,
    ) -> Div {
        let mut appearance = studio.appearance;
        let value = *(self.field)(&mut appearance);
        let (min, max) = (*self.range.start(), *self.range.end());
        let fraction = (value - min) as f32 / (max - min) as f32;
        let slider = self.clone();
        let disabled = studio.inspector_disabled();
        let row = studio
            .slider(Slider::Appearance(self.clone()), fraction, cx)
            .when(!disabled, |v| {
                v.on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                    let next = match event.keystroke.key.as_str() {
                        "left" | "down" => value.saturating_sub(1),
                        "right" | "up" => value.saturating_add(1),
                        "home" => min,
                        "end" => max,
                        _ => return,
                    };
                    slider.set(s, next, cx);
                    cx.stop_propagation();
                }))
            });
        let slider = self.clone();
        let weak = cx.weak_entity();
        v_flex()
            .child(
                h_flex()
                    .justify_between()
                    .when(studio.prefs.fa, |v| v.flex_row_reverse())
                    .child(studio.text(label, 12., colors().soft, 152.))
                    .child(
                        div()
                            .text_size(px(12. * studio.scale().min(1.25)))
                            .child(studio.number(&format!("{value}{unit}"))),
                    ),
            )
            .child(
                studio
                    .access
                    .expose(self.id, accesskit::Role::Slider, label, row)
                    .adjustment(
                        self.focus.clone(),
                        self.range.clone(),
                        value,
                        disabled,
                        move |next, _, cx| {
                            let _ = weak.update(cx, |s, cx| slider.set(s, next, cx));
                        },
                    ),
            )
    }
}
