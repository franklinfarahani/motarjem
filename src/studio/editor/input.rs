//! Caption and search fields. Cosmic Text owns shaping, hit testing, selection and
//! movement. GPUI sends Windows text input and IME ranges in UTF-16 units.
use super::CaptionDraft;
use crate::studio::{release_image, view::persian, windows::palette::colors};
use cosmic_text::{
    Action as EditAction, Attrs, Buffer, Color, Cursor, Edit, Editor, Family, Metrics, Motion,
    Selection, Shaping, Wrap,
};
use gpui::*;
use image::{Frame, Rgba, RgbaImage};
use std::ops::Range;
use std::sync::Arc;

pub type CaptionInput = ShapedInput<CaptionDraft>;
pub type SearchInput = ShapedInput<String>;

pub trait InputContent: 'static {
    const SINGLE_LINE: bool;
    fn text(&self) -> &str;
    fn set_text(&mut self, text: String);
}

impl InputContent for CaptionDraft {
    const SINGLE_LINE: bool = false;
    fn text(&self) -> &str {
        &self.cue.text
    }
    fn set_text(&mut self, text: String) {
        self.cue.text = text;
    }
}

impl InputContent for String {
    const SINGLE_LINE: bool = true;
    fn text(&self) -> &str {
        self
    }
    fn set_text(&mut self, text: String) {
        *self = text;
    }
}

pub struct ShapedInput<T> {
    pub(in crate::studio) draft: T,
    pub focus: FocusHandle,
    typesetter: persian::Typesetter,
    editor: Editor<'static>,
    pub(super) marked: Option<Range<usize>>,
    bounds: Bounds<Pixels>,
    image: Option<Arc<RenderImage>>,
    dirty: bool,
    zoom: f32,
    scroll_x: i32,
    undo: Vec<Editor<'static>>,
    redo: Vec<Editor<'static>>,
}

impl SearchInput {
    pub(in crate::studio) fn reset(&mut self, cx: &mut Context<Self>) {
        self.marked = None;
        self.select(0..self.value().encode_utf16().count());
        self.editor.delete_selection();
        self.undo.clear();
        self.redo.clear();
        self.refresh(true, cx);
    }
}

pub struct Changed;
impl<T: InputContent> EventEmitter<Changed> for ShapedInput<T> {}

impl<T: InputContent> ShapedInput<T> {
    pub(in crate::studio) fn new(draft: T, cx: &mut Context<Self>) -> Self {
        let mut typesetter = persian::Typesetter::new();
        let mut buffer = Buffer::new(&mut typesetter.fonts, Metrics::new(44., 76.));
        buffer.set_text(
            &mut typesetter.fonts,
            "",
            &Attrs::new().family(Family::Name("Noto Sans Arabic")),
            Shaping::Advanced,
        );
        if T::SINGLE_LINE {
            buffer.set_wrap(&mut typesetter.fonts, Wrap::None);
        }
        let mut editor = Editor::new(buffer);
        editor.insert_string(draft.text(), None);
        Self {
            draft,
            focus: cx.focus_handle().tab_stop(T::SINGLE_LINE),
            typesetter,
            editor,
            marked: None,
            bounds: Bounds::default(),
            image: None,
            dirty: true,
            zoom: 1.,
            scroll_x: 0,
            undo: vec![],
            redo: vec![],
        }
    }

    pub fn value(&self) -> &str {
        self.draft.text()
    }

    fn buffer_text(&self) -> String {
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

    pub(in crate::studio) fn select(&mut self, range: Range<usize>) {
        self.editor.set_selection(if range.start == range.end {
            Selection::None
        } else {
            Selection::Normal(self.cursor(range.start))
        });
        self.editor.set_cursor(self.cursor(range.end));
    }

    pub(in crate::studio) fn selected(&self) -> Range<usize> {
        let cur = self.editor.cursor();
        let (start, end) = self.editor.selection_bounds().unwrap_or((cur, cur));
        self.offset(start)..self.offset(end)
    }

    pub(in crate::studio) fn selection(&self) -> UTF16Selection {
        let range = self.selected();
        UTF16Selection {
            reversed: !range.is_empty() && self.offset(self.editor.cursor()) == range.start,
            range,
        }
    }

    fn snapshot(&mut self) {
        if self.undo.len() == 64 {
            self.undo.remove(0);
        }
        self.undo.push(self.editor.clone());
        self.redo.clear();
    }

    pub(in crate::studio) fn refresh(&mut self, changed: bool, cx: &mut Context<Self>) {
        self.dirty = true;
        if changed {
            self.draft.set_text(self.buffer_text());
            cx.emit(Changed);
        }
        cx.notify();
    }

    pub(in crate::studio) fn replace_all(&mut self, text: &str, cx: &mut Context<Self>) {
        self.replace(Some(0..self.value().encode_utf16().count()), text, cx);
    }

    pub(in crate::studio) fn replace(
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
        let newline = if T::SINGLE_LINE { " " } else { "\n" };
        let text = text.replace("\r\n", newline).replace(['\r', '\n'], newline);
        self.editor.insert_string(&text, None);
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
        if T::SINGLE_LINE && k == "enter" {
            cx.stop_propagation();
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
        let x = (f32::from(pos.x - self.bounds.left()) * 2.) as i32 + self.scroll_x;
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

    pub(in crate::studio) fn recolor(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        cx.notify();
    }

    fn caret_position(&self) -> Option<(i32, i32)> {
        self.editor.cursor_position().or_else(|| {
            // In a mixed-direction line, the logical end can be in the middle
            // of the visual glyph list. Cosmic Text 0.14 only checks its last glyph.
            let cursor = self.editor.cursor();
            self.editor.with_buffer(|b| {
                b.layout_runs()
                    .filter(|run| run.line_i == cursor.line)
                    .find_map(|run| {
                        let glyph = run.glyphs.iter().find(|g| g.end == cursor.index)?;
                        let x = if glyph.level.is_rtl() {
                            glyph.x
                        } else {
                            glyph.x + glyph.w
                        };
                        Some((x as i32, run.line_top as i32))
                    })
            })
        })
    }

    fn caret_bounds(&self, bounds: Bounds<Pixels>) -> Option<Bounds<Pixels>> {
        let (x, y) = self.caret_position()?;
        let (top, height) = if T::SINGLE_LINE {
            let height = px(20. * self.zoom);
            ((bounds.size.height - height) / 2., height)
        } else {
            (px(y as f32 / 2.), px(40. * self.zoom))
        };
        Some(Bounds::new(
            bounds.origin + point(px((x - self.scroll_x) as f32 / 2.), top),
            size(px(1.5), height),
        ))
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
                    if T::SINGLE_LINE {
                        Metrics::new(32. * zoom, h as f32)
                    } else {
                        Metrics::new(46. * zoom, 80. * zoom)
                    },
                    Some((w - 3) as f32),
                    Some(h as f32),
                )
            });
            self.editor.shape_as_needed(&mut t.fonts, false);
            // Cosmic Text draws unwrapped runs in buffer coordinates. Keep the caret
            // visible on either side and use the same offset for clicks and IME bounds.
            if T::SINGLE_LINE {
                let x = self.caret_position().map_or(0, |p| p.0);
                let width = w as i32 - 3;
                let fits = self
                    .editor
                    .with_buffer(|b| b.layout_runs().all(|r| r.line_w <= width as f32));
                self.scroll_x = if fits {
                    0
                } else {
                    self.scroll_x.clamp(x - width, x)
                };
            }
            let mut pixels = RgbaImage::new(w, h);
            let palette = colors();
            let color = |rgb: u32| Color::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
            let ink = color(palette.ink);
            let t = &mut self.typesetter;
            self.editor.draw(
                &mut t.fonts,
                &mut t.cache,
                ink,
                Color::rgba(0, 0, 0, 0),
                color(palette.primary),
                color(palette.on_primary),
                |x, y, width, height, c| {
                    let x = x - self.scroll_x;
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
        if self.focus.is_focused(window)
            && let Some(caret) = self.caret_bounds(bounds)
        {
            window.paint_quad(fill(caret.intersect(&bounds), rgb(colors().accent)));
        }
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(image) = self.image.take() {
            release_image(image, cx);
        }
    }
}

impl<T: InputContent> Render for ShapedInput<T> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        let focus = self.focus.clone();
        div()
            .id("shaped-input")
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

impl<T: InputContent> EntityInputHandler for ShapedInput<T> {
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
        Some(self.selection())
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
        self.caret_bounds(bounds)
    }
    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let p = self.bounds.localize(&point)?;
        self.editor
            .with_buffer(|b| {
                b.hit(
                    f32::from(p.x) * 2. + self.scroll_x as f32,
                    f32::from(p.y) * 2.,
                )
            })
            .map(|c| self.offset(c))
    }
}
