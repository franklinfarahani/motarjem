//! In-app caption field. Cosmic Text owns shaping, hit testing, selection and
//! movement. GPUI sends Windows text input and IME ranges in UTF-16 units.
use super::*;
use cosmic_text::{
    Action as EditAction, Attrs, Buffer, Color, Cursor, Edit, Editor, Family, Metrics, Motion,
    Selection, Shaping,
};
use image::{Frame, Rgba, RgbaImage};
use std::ops::Range;

pub struct CaptionInput {
    pub focus: FocusHandle,
    typesetter: persian::Typesetter,
    editor: Editor<'static>,
    marked: Option<Range<usize>>,
    bounds: Bounds<Pixels>,
    image: Option<Arc<RenderImage>>,
    dirty: bool,
    zoom: f32,
    undo: Vec<Editor<'static>>,
    redo: Vec<Editor<'static>>,
}

pub struct Changed;
impl EventEmitter<Changed> for CaptionInput {}

impl CaptionInput {
    pub fn new(text: &str, cx: &mut Context<Self>) -> Self {
        let mut typesetter = persian::Typesetter::new();
        let mut buffer = Buffer::new(&mut typesetter.fonts, Metrics::new(44., 76.));
        buffer.set_text(
            &mut typesetter.fonts,
            "",
            &Attrs::new().family(Family::Name("Noto Sans Arabic")),
            Shaping::Advanced,
        );
        let mut editor = Editor::new(buffer);
        editor.insert_string(&media::persian_digits(text), None);
        Self {
            focus: cx.focus_handle(),
            typesetter,
            editor,
            marked: None,
            bounds: Bounds::default(),
            image: None,
            dirty: true,
            zoom: 1.,
            undo: vec![],
            redo: vec![],
        }
    }

    pub fn value(&self) -> String {
        self.editor.with_buffer(|b| {
            b.lines
                .iter()
                .map(|l| l.text())
                .collect::<Vec<_>>()
                .join("\n")
        })
    }

    fn offset(&self, cursor: Cursor) -> usize {
        self.editor.with_buffer(|b| {
            let before: usize = b.lines[..cursor.line]
                .iter()
                .map(|l| l.text().encode_utf16().count() + 1)
                .sum();
            before
                + b.lines[cursor.line].text()[..cursor.index]
                    .encode_utf16()
                    .count()
        })
    }

    fn cursor(&self, mut offset: usize) -> Cursor {
        self.editor.with_buffer(|b| {
            for (row, line) in b.lines.iter().enumerate() {
                for (i, ch) in line.text().char_indices() {
                    if offset < ch.len_utf16() {
                        return Cursor::new(row, i);
                    }
                    offset -= ch.len_utf16();
                }
                if offset == 0 || row + 1 == b.lines.len() {
                    return Cursor::new(row, line.text().len());
                }
                offset -= 1;
            }
            Cursor::default()
        })
    }

    pub(super) fn select(&mut self, range: Range<usize>) {
        self.editor.set_selection(if range.is_empty() {
            Selection::None
        } else {
            Selection::Normal(self.cursor(range.start))
        });
        self.editor.set_cursor(self.cursor(range.end));
    }

    pub(super) fn selected(&self) -> Range<usize> {
        let cur = self.editor.cursor();
        let (start, end) = self.editor.selection_bounds().unwrap_or((cur, cur));
        self.offset(start)..self.offset(end)
    }

    fn snapshot(&mut self) {
        if self.undo.len() == 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.editor.clone());
        self.redo.clear();
    }

    pub(super) fn refresh(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.dirty = true;
        if changed {
            cx.emit(Changed);
        }
        cx.notify();
    }

    pub(super) fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if self.marked.is_none() {
            self.snapshot();
        }
        if let Some(r) = range.or(self.marked.take()) {
            self.select(r);
        }
        self.editor.insert_string(
            &media::persian_digits(text)
                .replace("\r\n", "\n")
                .replace('\r', "\n"),
            None,
        );
        self.refresh(true, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let m = key.modifiers;
        let ctrl = m.control && !m.alt;
        let k = key.key.as_str();
        if self.marked.is_some() || m.alt || (ctrl && k == "enter") {
            return;
        }
        let motion = match k {
            "left" => Some(if ctrl { Motion::LeftWord } else { Motion::Left }),
            "right" => Some(if ctrl {
                Motion::RightWord
            } else {
                Motion::Right
            }),
            "up" => Some(Motion::Up),
            "down" => Some(Motion::Down),
            "home" => Some(if ctrl {
                Motion::BufferStart
            } else {
                Motion::Home
            }),
            "end" => Some(if ctrl { Motion::BufferEnd } else { Motion::End }),
            _ => None,
        };
        let mut changed = false;
        if let Some(motion) = motion {
            if !m.shift {
                self.editor.set_selection(Selection::None);
            } else if self.editor.selection() == Selection::None {
                self.editor
                    .set_selection(Selection::Normal(self.editor.cursor()));
            }
            self.editor
                .action(&mut self.typesetter.fonts, EditAction::Motion(motion));
        } else {
            match (ctrl, k) {
                (true, "a") => self.select(0..self.value().encode_utf16().count()),
                (true, "c" | "x") => {
                    if let Some(text) = self.editor.copy_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        if k == "x" {
                            self.snapshot();
                            changed = self.editor.delete_selection();
                        }
                    }
                }
                (true, "v") => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|clip| clip.text()) {
                        self.replace(None, &text, cx);
                    }
                }
                (true, "z" | "y") => {
                    let (from, to) = if k == "y" || m.shift {
                        (&mut self.redo, &mut self.undo)
                    } else {
                        (&mut self.undo, &mut self.redo)
                    };
                    if let Some(previous) = from.pop() {
                        to.push(std::mem::replace(&mut self.editor, previous));
                        changed = true;
                    }
                }
                (_, "backspace" | "delete" | "enter") => {
                    self.snapshot();
                    let action = match k {
                        "backspace" => EditAction::Backspace,
                        "delete" => EditAction::Delete,
                        _ => EditAction::Enter,
                    };
                    self.editor.action(&mut self.typesetter.fonts, action);
                    changed = true;
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        self.refresh(changed, cx);
    }

    fn mouse(&mut self, pos: Point<Pixels>, count: usize, cx: &mut Context<Self>) {
        let x = (f32::from(pos.x - self.bounds.left()) * 2.) as i32;
        let y = (f32::from(pos.y - self.bounds.top()) * 2.) as i32;
        let action = match count {
            0 => EditAction::Drag { x, y },
            1 => EditAction::Click { x, y },
            2 => EditAction::DoubleClick { x, y },
            _ => EditAction::TripleClick { x, y },
        };
        self.editor.action(&mut self.typesetter.fonts, action);
        self.refresh(false, cx);
    }

    pub(super) fn recolor(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window) {
        let zoom = f32::from(window.rem_size()) / 18.;
        let resize = self.bounds.size != bounds.size || self.zoom != zoom;
        self.bounds = bounds;
        self.zoom = zoom;
        if self.dirty || resize {
            let w = (f32::from(bounds.size.width) * 2.).max(4.) as u32;
            let h = (f32::from(bounds.size.height) * 2.).max(4.) as u32;
            let t = &mut self.typesetter;
            self.editor.with_buffer_mut(|b| {
                b.set_metrics_and_size(
                    &mut t.fonts,
                    Metrics::new(46. * zoom, 80. * zoom),
                    Some((w - 3) as f32),
                    Some(h as f32),
                )
            });
            self.editor.shape_as_needed(&mut t.fonts, false);
            let mut pixels = RgbaImage::new(w, h);
            let palette = colors();
            let color = |rgb: u32| Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
            let ink = color(palette.ink);
            let caret = color(palette.accent);
            self.editor.draw(
                &mut t.fonts,
                &mut t.cache,
                ink,
                caret,
                color(if palette.contrast {
                    palette.selected
                } else {
                    0x4b4182
                }),
                if palette.contrast {
                    color(palette.on_selected)
                } else {
                    ink
                },
                |x, y, width, height, c| {
                    let width = if c == caret && width == 1 { 3 } else { width };
                    for yy in y.max(0)..(y + height as i32).min(h as i32) {
                        for xx in x.max(0)..(x + width as i32).min(w as i32) {
                            let dst = pixels.get_pixel_mut(xx as u32, yy as u32);
                            image::Pixel::blend(dst, &Rgba([c.b(), c.g(), c.r(), c.a()]));
                        }
                    }
                },
            );
            let next = Arc::new(RenderImage::new([Frame::new(pixels)]));
            if let Some(old) = self.image.replace(next) {
                let _ = window.drop_image(old);
            }
            self.dirty = false;
        }
        if let Some(image) = &self.image {
            let _ = window.paint_image(bounds, Default::default(), image.clone(), 0, false);
        }
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(image) = self.image.take() {
            release_image(image, cx);
        }
    }
}

impl Render for CaptionInput {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        div()
            .id("caption-input")
            .track_focus(&self.focus)
            .size_full()
            .cursor_text()
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus);
                    s.mouse(e.position, e.click_count, cx);
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    s.mouse(e.position, 0, cx);
                }
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        entity.update(cx, |s, _| s.paint(bounds, window));
                    },
                )
                .size_full(),
            )
    }
}

impl EntityInputHandler for CaptionInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.offset(self.cursor(range.start))..self.offset(self.cursor(range.end));
        let text: Vec<_> = self.value().encode_utf16().collect();
        let result = String::from_utf16(text.get(r.clone())?).ok();
        *actual = Some(r);
        result
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self.selected();
        Some(UTF16Selection {
            reversed: !range.is_empty() && self.offset(self.editor.cursor()) == range.start,
            range,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(r, text, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = r
            .as_ref()
            .or(self.marked.as_ref())
            .map_or_else(|| self.selected().start, |a| a.start);
        self.replace(r, text, cx);
        self.marked = (!text.is_empty()).then(|| start..self.offset(self.editor.cursor()));
        if let Some(range) = selection {
            self.select(start + range.start..start + range.end);
        }
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (x, y) = self.editor.cursor_position()?;
        Some(Bounds::new(
            bounds.origin + point(px(x as f32 / 2.), px(y as f32 / 2.)),
            size(px(2.), px(40. * self.zoom)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let p = self.bounds.localize(&point)?;
        self.editor
            .with_buffer(|b| b.hit(f32::from(p.x) * 2., f32::from(p.y) * 2.))
            .map(|c| self.offset(c))
    }
}

impl Studio {
    pub(super) fn edit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.cancel_drag(cx);
        self.stop();
        self.selected = Some(index);
        self.position = self.cues[index].start;
        let input = cx.new(|cx| CaptionInput::new(&self.cues[index].text, cx));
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
        self.draft = Some((index, input));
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
        let Some((i, input)) = self.draft.take() else {
            return;
        };
        self.cancel_drag(cx);
        let moved = self.position_changed();
        if apply && moved && !self.save_position() {
            // Both the text and position remain editable if the write failed.
            self.draft = Some((i, input));
            cx.notify();
            return;
        }
        if !apply {
            self.restore_position();
        }
        self.pending_preview = None;
        self.busy = false;
        input.update(cx, |input, cx| input.release(cx));
        let text = input.read(cx).value().trim().to_string();
        if apply && text != self.cues[i].text {
            self.cues[i].text = text;
            self.refresh_line(i, cx);
            self.edited = true;
            self.status(Status(
                "Caption updated. Export MP4 or save SRT to keep your edits.",
                "زیرنویس ویرایش شد. برای حفظ تغییرات، فایل MP4 یا SRT ذخیره کنید.",
            ));
        } else if apply && moved {
            self.position_saved();
        } else {
            self.ready();
        }
        self.preview(cx);
        cx.notify();
    }

    pub(super) fn edit_shortcut(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some((_, input)) = &self.draft else {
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

    pub(super) fn editing(
        &self,
        index: usize,
        input: Entity<CaptionInput>,
        cx: &Context<Self>,
    ) -> Div {
        let cue = &self.cues[index];
        let warning = self.caption_warning();
        let position_changed = self.position_changed();
        v_flex()
            .flex_1()
            .min_w_0()
            .bg(rgb(colors().panel))
            .p(px(20.))
            .gap(px(14.))
            .child(
                h_flex()
                    .justify_between()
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
                        colors().text(0xffd28a)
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
                            .caption(input, cx),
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
                                .child(self.text(message, 14., colors().text(0xffd28a), 460.)),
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
