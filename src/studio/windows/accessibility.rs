//! Native UI Automation for the custom-drawn GPUI controls.
//! Publish the controls that GPUI actually painted. Native callbacks may run
//! on another thread, so dispatch them back to the owning GPUI window.
use crate::studio::{Studio, editor};
use accesskit::{
    Action as A, ActionData, ActionRequest, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate,
};
use accesskit_windows::{HWND, SubclassingAdapter};
use gpui::*;
use gpui_component::{Disableable, Icon, Sizable, button::*, input::InputState};
use motarjem::library::Progress;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    rc::Rc,
};

const ROOT: NodeId = NodeId(0);
type Handler = Rc<dyn Fn(ActionRequest, &mut Window, &mut App)>;

#[derive(Default)]
struct Frame {
    nodes: Vec<(NodeId, Node)>,
    handlers: HashMap<NodeId, Handler>,
    focus: Option<NodeId>,
}

impl Frame {
    fn tree(&self) -> TreeUpdate {
        let mut root = Node::new(Role::Window);
        root.set_label(super::WINDOW_TITLE);
        let mut nodes = self.nodes.clone();
        for (id, node) in &nodes {
            if node.role() != Role::TextRun {
                root.push_child(*id);
            }
        }
        nodes.push((ROOT, root));
        TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(ROOT)),
            tree_id: TreeId::ROOT,
            focus: self.focus.unwrap_or(ROOT),
        }
    }
}

#[derive(Clone, Default)]
struct Controls(Rc<RefCell<Frame>>);
impl accesskit::ActivationHandler for Controls {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(self.0.borrow().tree())
    }
}
struct Requests(async_channel::Sender<ActionRequest>);
impl accesskit::ActionHandler for Requests {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.0.try_send(request);
    }
}

#[derive(Clone)]
pub struct Bridge {
    adapter: Rc<RefCell<SubclassingAdapter>>,
    controls: Controls,
}

impl Bridge {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let RawWindowHandle::Win32(raw) = window.window_handle().unwrap().as_raw() else {
            unreachable!("Windows application")
        };
        let (sender, receiver) = async_channel::unbounded::<ActionRequest>();
        let controls = Controls::default();
        let adapter = SubclassingAdapter::new(
            HWND(raw.hwnd.get() as _),
            controls.clone(),
            Requests(sender),
        );
        let actions = controls.clone();
        window
            .spawn(cx, async move |cx| {
                while let Ok(request) = receiver.recv().await {
                    let handler = actions
                        .0
                        .borrow()
                        .handlers
                        .get(&request.target_node)
                        .cloned();
                    if let Some(handler) = handler
                        && cx.update(|w, cx| handler(request, w, cx)).is_err()
                    {
                        break;
                    }
                }
            })
            .detach();
        Self {
            adapter: Rc::new(RefCell::new(adapter)),
            controls,
        }
    }

    pub fn begin(&self, window: &Window, cx: &mut App) {
        *self.controls.0.borrow_mut() = Frame::default();
        let adapter = self.adapter.clone();
        let controls = self.controls.clone();
        window.defer(cx, move |_, _| {
            let events = adapter
                .borrow_mut()
                .update_if_active(|| controls.0.borrow().tree());
            if let Some(events) = events {
                events.raise();
            }
        });
    }

    pub fn expose(
        &self,
        key: impl Into<ElementId>,
        role: Role,
        label: &str,
        child: impl IntoElement,
    ) -> Accessible {
        let key = key.into();
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        let mut node = Node::new(role);
        node.set_author_id(key.to_string());
        // AccessKit derives the accessible name of a static label from its value.
        if role == Role::Label {
            node.set_value(label);
        } else {
            node.set_label(label);
        }
        Accessible {
            controls: self.controls.clone(),
            id: NodeId(hash.finish()),
            node: Some(node),
            run: None,
            focus: None,
            handler: None,
            child: child.into_any_element(),
        }
    }
}

/// A transparent element retains the child layout and reports its final
/// physical bounds and focus, including when clipping or scrolling a list.
pub struct Accessible {
    controls: Controls,
    id: NodeId,
    node: Option<Node>,
    run: Option<(NodeId, Node)>,
    focus: Option<FocusHandle>,
    handler: Option<Handler>,
    child: AnyElement,
}

impl Accessible {
    fn node(&mut self) -> &mut Node {
        self.node.as_mut().unwrap()
    }

    fn action(
        mut self,
        focus: FocusHandle,
        handler: impl Fn(ActionRequest, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.node().add_action(A::Focus);
        self.focus = Some(focus.clone());
        self.handler = Some(Rc::new(move |request, window, cx| {
            if request.action == A::Focus {
                window.focus(&focus);
            } else {
                handler(request, window, cx);
            }
        }));
        self
    }

    pub fn live(mut self, error: bool) -> Self {
        self.node().set_live(if error {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
        self
    }

    pub fn progress(mut self, progress: Option<&(Arc<Progress>, u64)>) -> Self {
        if let Some((progress, total)) = progress {
            let done = progress.done.load(Ordering::Relaxed).min(*total);
            let percent = (done as f64 * 100. / (*total).max(1) as f64).floor();
            let node = self.node();
            node.set_role(Role::ProgressIndicator);
            node.set_numeric_value(percent);
            node.set_min_numeric_value(0.);
            node.set_max_numeric_value(100.);
        }
        self
    }

    pub fn slider(mut self, s: &Studio, cx: &Context<Studio>) -> Self {
        let node = self.node();
        node.set_numeric_value(s.playback_position() as f64 / 1000.);
        node.set_min_numeric_value(0.);
        node.set_max_numeric_value(s.timeline.duration() as f64 / 1000.);
        node.set_numeric_value_step(1.);
        node.set_description(s.tr(
            "Use the arrow keys to move one second at a time. Page Up and Page Down jump between captions.",
            "با کلیدهای جهت، یک ثانیه جلو یا عقب بروید. با Page Up و Page Down بین زیرنویس‌ها جابه‌جا شوید.",
        ));
        if s.busy || s.timeline.duration() == 0 {
            node.set_disabled();
            return self;
        }
        node.add_action(A::SetValue);
        let studio = cx.weak_entity();
        self.action(s.seek_focus.clone(), move |request, _, cx| {
            if let Some(ActionData::NumericValue(value)) = request.data {
                let _ = studio.update(cx, |s, cx| s.seek((value * 1000.).round() as u64, cx));
            }
        })
    }

    pub fn adjustment(
        mut self,
        focus: FocusHandle,
        range: std::ops::RangeInclusive<u8>,
        value: u8,
        disabled: bool,
        set: impl Fn(u8, &mut Window, &mut App) + 'static,
    ) -> Self {
        let node = self.node();
        node.set_numeric_value(value.into());
        node.set_min_numeric_value((*range.start()).into());
        node.set_max_numeric_value((*range.end()).into());
        node.set_numeric_value_step(1.);
        if disabled {
            node.set_disabled();
            return self;
        }
        node.add_action(A::SetValue);
        self.action(focus, move |request, window, cx| {
            if let Some(ActionData::NumericValue(value)) = request.data {
                set(value.round() as u8, window, cx);
            }
        })
    }

    pub fn text_input(mut self, input: Entity<InputState>, cx: &App) -> Self {
        self.node().set_value(input.read(cx).value().to_string());
        self.node().add_action(A::SetValue);
        self.action(
            input.read(cx).focus_handle(cx),
            move |request, window, cx| {
                if let Some(ActionData::Value(text)) = request.data {
                    input.update(cx, |s, cx| s.set_value(text.into_string(), window, cx));
                }
            },
        )
    }

    pub fn shaped_input<T: editor::InputContent>(
        mut self,
        input: Entity<editor::ShapedInput<T>>,
        cx: &App,
    ) -> Self {
        let field = input.read(cx);
        let value = field.value();
        let run_id = NodeId(!self.id.0);
        let mut run = Node::new(Role::TextRun);
        run.set_character_lengths(
            value
                .chars()
                .map(|c| c.len_utf8() as u8)
                .collect::<Vec<_>>(),
        );
        run.set_word_starts(
            value
                .chars()
                .zip(value.chars().skip(1))
                .enumerate()
                .filter(|(_, (prev, next))| prev.is_whitespace() && !next.is_whitespace())
                .filter_map(|(i, _)| u8::try_from(i + 1).ok())
                .collect::<Vec<_>>(),
        );
        run.set_value(value);
        let pos = |end| accesskit::TextPosition {
            node: run_id,
            character_index: char::decode_utf16(value.encode_utf16().take(end)).count(),
        };
        let selection = field.selection();
        let range = selection.range;
        let (anchor, focus) = if selection.reversed {
            (range.end, range.start)
        } else {
            (range.start, range.end)
        };
        let node = self.node();
        node.set_text_selection(accesskit::TextSelection {
            anchor: pos(anchor),
            focus: pos(focus),
        });
        node.push_child(run_id);
        node.set_value(value);
        node.add_action(A::SetValue);
        node.add_action(A::SetTextSelection);
        self.run = Some((run_id, run));
        self.action(field.focus.clone(), move |request, _, cx| {
            input.update(cx, |s, cx| match request.data {
                Some(ActionData::Value(value)) => s.replace_all(&value, cx),
                Some(ActionData::SetTextSelection(selection)) => {
                    let text = s.value();
                    let offset = |p: accesskit::TextPosition| {
                        text.chars()
                            .take(p.character_index)
                            .map(char::len_utf16)
                            .sum()
                    };
                    s.select(offset(selection.anchor)..offset(selection.focus));
                    s.refresh(false, cx);
                }
                _ => {}
            });
        })
    }
}

impl IntoElement for Accessible {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for Accessible {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let physical = |px: Pixels| f64::from(f32::from(px) * window.scale_factor());
        let rect = accesskit::Rect::new(
            physical(bounds.left()),
            physical(bounds.top()),
            physical(bounds.right()),
            physical(bounds.bottom()),
        );
        let mut node = self.node.take().unwrap();
        node.set_bounds(rect);
        let mut frame = self.controls.0.borrow_mut();
        if self.focus.as_ref().is_some_and(|h| h.is_focused(window)) {
            frame.focus = Some(self.id);
        }
        if let Some(handler) = self.handler.take() {
            frame.handlers.insert(self.id, handler);
        }
        frame.nodes.push((self.id, node));
        if let Some((id, mut run)) = self.run.take() {
            run.set_bounds(rect);
            frame.nodes.push((id, run));
        }
        drop(frame);
        self.child.paint(window, cx);
    }
}

// Keep gpui-component's button layout, focus handling and styling. Both the
// native Invoke pattern and GPUI input call the same listener.
#[derive(IntoElement)]
pub struct Control {
    button: Button,
    id: ElementId,
    bridge: Bridge,
    label: String,
    description: Option<SharedString>,
    disabled: bool,
    selected: Option<bool>,
    invoke: Option<Handler>,
}
impl Control {
    pub fn new(bridge: &Bridge, id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            button: Button::new(id.clone()),
            id,
            bridge: bridge.clone(),
            label: String::new(),
            description: None,
            disabled: false,
            selected: None,
            invoke: None,
        }
    }
    pub fn named(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    pub fn describe(mut self, details: &str) -> Self {
        self.label.push_str(" • ");
        self.label.push_str(details);
        self
    }
    pub fn checked(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let handler = Rc::new(handler);
        let click = handler.clone();
        self.button = self.button.on_click(move |e, w, cx| click(e, w, cx));
        self.invoke = Some(Rc::new(move |request, w, cx| {
            if request.action == A::Click {
                handler(&ClickEvent::default(), w, cx)
            }
        }));
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self.button = self.button.disabled(disabled);
        self
    }
    pub fn tooltip(mut self, value: impl Into<SharedString>) -> Self {
        let value = value.into();
        if self.label.is_empty() {
            self.label = value.to_string();
        } else if self.label != value.as_ref() {
            self.description = Some(value.clone());
        }
        self.button = self.button.tooltip(value);
        self
    }
    pub fn outline(mut self) -> Self {
        self.button = self.button.outline();
        self
    }
    pub fn compact(mut self) -> Self {
        self.button = self.button.compact();
        self
    }
    pub fn rounded(mut self, value: impl Into<ButtonRounded>) -> Self {
        self.button = self.button.rounded(value);
        self
    }
    pub fn label(mut self, value: impl Into<SharedString>) -> Self {
        self.button = self.button.label(value);
        self
    }
    pub fn loading(mut self, value: bool) -> Self {
        self.disabled |= value;
        self.button = self.button.loading(value);
        self
    }
    pub fn icon(mut self, value: impl Into<Icon>) -> Self {
        self.button = self.button.icon(value);
        self
    }
    pub fn tab_stop(mut self, value: bool) -> Self {
        self.button = self.button.tab_stop(value);
        self
    }
}
impl Sizable for Control {
    fn with_size(mut self, value: impl Into<gpui_component::Size>) -> Self {
        self.button = self.button.with_size(value);
        self
    }
}
impl ButtonVariants for Control {
    fn with_variant(mut self, variant: ButtonVariant) -> Self {
        self.button = self.button.with_variant(variant);
        self
    }
}
impl Styled for Control {
    fn style(&mut self) -> &mut StyleRefinement {
        self.button.style()
    }
}
impl InteractiveElement for Control {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.button.interactivity()
    }
}
impl ParentElement for Control {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.button.extend(elements)
    }
}
impl RenderOnce for Control {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Render the button in this same GPUI ID scope. Wrapping it in another
        // Component would give use_keyed_state a different focus handle.
        let focus = window
            .use_keyed_state(self.id.clone(), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let mut accessible = self.bridge.expose(
            self.id,
            Role::Button,
            &self.label,
            self.button.render(window, cx),
        );
        if let Some(description) = self.description {
            accessible.node().set_description(description.to_string());
        }
        if let Some(selected) = self.selected {
            accessible.node().set_toggled(if selected {
                accesskit::Toggled::True
            } else {
                accesskit::Toggled::False
            });
        }
        if self.disabled {
            accessible.node().set_disabled();
        } else if let Some(handler) = self.invoke {
            accessible.node().add_action(A::Click);
            accessible = accessible.action(focus, move |r, w, cx| handler(r, w, cx));
        }
        accessible
    }
}
