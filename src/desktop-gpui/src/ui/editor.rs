//! One editor window: the document, its history and everything the user
//! interacts with (tools, selection, plans, panels, dialogs).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AppContext as _, App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, Font, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, SharedString, Subscription, TextAlign, Window, point, px,
};

use crate::geometry::{self, Measure, Point as VPoint, Rect};
use crate::model::{self, *};
use crate::scene::{self, Slot};
use crate::settings::Settings;
use crate::theme::Theme;
use crate::ui::text_field::{FieldOptions, TextField, TextFieldEvent, VAlign};

/// Screen pixels per logical unit at 100 % zoom.
pub const BASE_PX: f32 = 16.0;
pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 5.0;
pub const MAX_TITLE: usize = 64;
const DRAG_THRESHOLD: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Pointer,
    Link,
    Create(ElementType),
}

impl Tool {
    /// Tool number as in the web editor (`selectTool`): -1 pointer, 0 link, 1.. creation.
    pub fn from_index(i: i32) -> Tool {
        match i {
            0 => Tool::Link,
            1..=7 => Tool::Create(ElementType::ALL[(i - 1) as usize]),
            _ => Tool::Pointer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldKey {
    pub node: NodeId,
    pub slot: Slot,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub node: Option<NodeId>,
    pub branch: Option<usize>,
    pub slot: Option<Slot>,
}

enum Drag {
    Pending { start: gpui::Point<Pixels>, hit: Hit, shift: bool, click_count: usize, button: MouseButton },
    Move { last: VPoint, before: Document },
    Rubber { start: VPoint, current: VPoint, base: Vec<NodeId> },
    Pan { last: gpui::Point<Pixels> },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    Undo,
    Redo,
    Delete,
    Cut,
    Copy,
    Paste,
    Add(ElementType),
    Decompose(ParentRef),
    UnlinkChildren(NodeId),
    UnlinkFromParent(NodeId),
    UnlinkConditions(NodeId),
    DecomposeElsewhere(NodeId),
    DecomposeHere(NodeId),
    AddStopCondition(NodeId),
    TransformToSwitch(NodeId),
    ExportSelection(ExportFormat),
    ExportSubtree(NodeId, ExportFormat),
    AddToLibrary,
    AlignHere(NodeId),
    DeleteLibraryEntry(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportFormat {
    Af,
    Png,
    Jpg,
    Svg,
    Pdf,
    Csv,
    Md,
}

#[derive(Clone, Debug)]
pub enum MenuItem {
    Action { label: SharedString, shortcut: Option<SharedString>, action: MenuAction, disabled: bool },
    Submenu { label: SharedString, items: Vec<MenuItem> },
    Heading(SharedString),
    Separator,
}

pub struct ContextMenu {
    pub position: gpui::Point<Pixels>,
    pub items: Vec<MenuItem>,
    pub open_submenu: Option<usize>,
}

pub enum Dialog {
    Bounds(crate::ui::dialogs::BoundsDialog),
    AddToLibrary(crate::ui::dialogs::AddToLibraryDialog),
    Shortcuts,
    About,
    Confirm { message: SharedString, detail: SharedString, action: ConfirmAction },
    Message { message: SharedString, detail: SharedString },
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    Anomaly(crate::anomalies::Finding),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Library,
    Dictionary,
    Anomalies,
}

pub struct Editor {
    pub focus_handle: FocusHandle,
    pub doc: Document,
    pub history: History,
    pub path: Option<PathBuf>,
    pub title_field: Entity<TextField>,
    pub plan: PlanId,
    pub selection: Vec<NodeId>,
    pub tool: Tool,
    pub link_source: Option<ParentRef>,
    pub zoom: f64,
    pub scroll: HashMap<PlanId, VPoint>,
    pub mouse: VPoint,
    /// The element under the mouse while no button is held.
    pub hovered: Option<NodeId>,
    drag: Option<Drag>,
    pub fields: HashMap<FieldKey, (Entity<TextField>, Subscription)>,
    editing: Option<(FieldKey, Document)>,
    pub canvas_bounds: Rc<Cell<Bounds<Pixels>>>,
    pub context_menu: Option<ContextMenu>,
    pub dialog: Option<Dialog>,
    pub panel: Option<Panel>,
    pub settings: Settings,
    pub theme: Theme,
    pub exam: bool,
    pub flash: Option<(NodeId, std::time::Instant)>,
    pub library: crate::ui::library_panel::LibraryState,
    pub dictionary: crate::ui::dictionary_panel::DictionaryState,
    pub anomalies: crate::ui::anomalies_panel::AnomaliesState,
    pub zoom_field: Entity<TextField>,
    pub last_window_title: String,
    pub close_confirmed: bool,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// Text measurement through the window's text system.
pub struct WindowMeasure<'a> {
    pub window: &'a Window,
    pub font: Font,
}

impl Measure for WindowMeasure<'_> {
    fn text_width(&self, text: &str, font_size: f64) -> f64 {
        if text.is_empty() {
            return 0.0;
        }
        let run = gpui::TextRun {
            len: text.len(),
            font: self.font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = self.window.text_system().shape_line(SharedString::from(text.to_owned()), px(100.), &[run], None);
        f64::from(f32::from(line.width())) / 100.0 * font_size
    }
}

pub fn ui_font() -> Font {
    gpui::font(".SystemUIFont")
}

impl Editor {
    pub fn new(doc: Document, path: Option<PathBuf>, title: String, exam: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = Settings::load();
        let theme = crate::theme::by_name(&settings.theme);
        let title_field = cx.new(|cx| {
            TextField::new(
                title,
                FieldOptions {
                    align: TextAlign::Left,
                    wrap: false,
                    max_len: Some(MAX_TITLE),
                    always_interactive: true,
                    placeholder: "Sans titre".into(),
                    ..Default::default()
                },
                window,
                cx,
            )
        });
        let zoom_field = cx.new(|cx| {
            TextField::new(
                format!("{}%", (settings.zoom * 100.0).round()),
                FieldOptions { align: TextAlign::Center, wrap: false, always_interactive: true, ..Default::default() },
                window,
                cx,
            )
        });
        let subscriptions = vec![
            cx.subscribe_in(&title_field, window, |this, field, ev: &TextFieldEvent, window, cx| {
                if *ev == TextFieldEvent::Committed {
                    let text = field.read(cx).text().trim().to_owned();
                    let text = if text.is_empty() { "Sans titre".to_owned() } else { text };
                    field.update(cx, |f, cx| f.set_text(&text, cx));
                    this.refocus(window, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&zoom_field, window, |this, field, ev: &TextFieldEvent, window, cx| {
                if *ev == TextFieldEvent::Committed {
                    let text = field.read(cx).text().replace(['%', ' '], "").replace(',', ".");
                    if let Ok(v) = text.parse::<f64>() {
                        this.set_zoom(v / 100.0, None, cx);
                    }
                    let shown = format!("{}%", (this.zoom * 100.0).round());
                    field.update(cx, |f, cx| f.set_text(&shown, cx));
                    this.refocus(window, cx);
                }
            }),
        ];
        let zoom = settings.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let mut editor = Self {
            focus_handle: cx.focus_handle(),
            doc,
            history: History::new(),
            path,
            title_field,
            plan: MAIN_PLAN,
            selection: Vec::new(),
            tool: Tool::Pointer,
            link_source: None,
            zoom,
            scroll: HashMap::new(),
            mouse: VPoint::new(10.0, 10.0),
            hovered: None,
            drag: None,
            fields: HashMap::new(),
            editing: None,
            canvas_bounds: Rc::new(Cell::new(Bounds::default())),
            context_menu: None,
            dialog: None,
            panel: None,
            settings,
            theme,
            exam,
            flash: None,
            library: Default::default(),
            dictionary: Default::default(),
            anomalies: Default::default(),
            zoom_field,
            last_window_title: String::new(),
            close_confirmed: false,
            _subscriptions: subscriptions,
        };
        editor.library.init(window, cx);
        editor.dictionary.init(window, cx);
        editor.schedule_analysis(cx);
        editor
    }

    pub fn title(&self, cx: &App) -> String {
        self.title_field.read(cx).text().to_owned()
    }

    pub fn set_title(&mut self, title: &str, cx: &mut Context<Self>) {
        let title: String = title.chars().take(MAX_TITLE).collect();
        self.title_field.update(cx, |f, cx| f.set_text(&title, cx));
    }

    pub fn is_dirty(&self) -> bool {
        self.history.is_dirty()
    }

    pub fn measure<'a>(&self, window: &'a Window) -> WindowMeasure<'a> {
        WindowMeasure { window, font: ui_font() }
    }

    pub fn unit(&self) -> f32 {
        BASE_PX * self.zoom as f32
    }

    pub fn scroll(&self) -> VPoint {
        self.scroll.get(&self.plan).copied().unwrap_or(VPoint::new(-2.0, -2.0))
    }

    pub fn set_scroll(&mut self, p: VPoint) {
        self.scroll.insert(self.plan, p);
    }

    /// Window position → model position.
    pub fn to_model(&self, p: gpui::Point<Pixels>) -> VPoint {
        let b = self.canvas_bounds.get();
        let s = self.scroll();
        let u = self.unit() as f64;
        VPoint::new(
            f64::from(f32::from(p.x - b.origin.x)) / u + s.x,
            f64::from(f32::from(p.y - b.origin.y)) / u + s.y,
        )
    }

    /// Model position → position relative to the canvas origin.
    pub fn to_canvas(&self, p: VPoint) -> gpui::Point<Pixels> {
        let s = self.scroll();
        let u = self.unit() as f64;
        point(px(((p.x - s.x) * u) as f32), px(((p.y - s.y) * u) as f32))
    }

    pub fn refocus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    // ---------------------------------------------------------------------------
    // Document changes

    /// Run a document change as one undoable action.
    pub fn apply(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Self)) {
        let before = self.doc.clone();
        f(self);
        self.after_change(before, cx);
    }

    pub fn after_change(&mut self, before: Document, cx: &mut Context<Self>) {
        self.selection.retain(|id| self.doc.exists(*id));
        if let Some(src) = self.link_source
            && !self.doc.exists(src.node)
        {
            self.link_source = None;
        }
        if !self.doc.plan(self.plan).is_some() {
            self.plan = MAIN_PLAN;
        }
        self.history.commit(before, &self.doc);
        self.sync_fields(cx);
        self.schedule_analysis(cx);
        cx.notify();
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        if self.history.undo(&mut self.doc) {
            self.after_history(cx);
        }
    }

    pub fn redo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        if self.history.redo(&mut self.doc) {
            self.after_history(cx);
        }
    }

    fn after_history(&mut self, cx: &mut Context<Self>) {
        self.selection.retain(|id| self.doc.exists(*id));
        if self.doc.plan(self.plan).is_none() {
            self.plan = MAIN_PLAN;
        }
        self.link_source = None;
        self.sync_fields(cx);
        self.schedule_analysis(cx);
        cx.notify();
    }

    /// Replace the whole document (open in place).
    pub fn load_document(&mut self, doc: Document, path: Option<PathBuf>, title: String, cx: &mut Context<Self>) {
        self.doc = doc;
        self.path = path;
        self.history.reset();
        self.plan = MAIN_PLAN;
        self.selection.clear();
        self.link_source = None;
        self.fields.clear();
        self.scroll.clear();
        self.set_title(&title, cx);
        self.schedule_analysis(cx);
        cx.notify();
    }

    /// Push model text into fields that aren't being edited; drop stale fields.
    pub fn sync_fields(&mut self, cx: &mut Context<Self>) {
        let doc = &self.doc;
        self.fields.retain(|key, _| scene::slot_text(doc, key.node, key.slot).is_some());
        for (key, (field, _)) in &self.fields {
            let text = scene::slot_text(&self.doc, key.node, key.slot).unwrap_or_default();
            if field.read(cx).text() != text {
                field.update(cx, |f, cx| f.set_text(&text, cx));
            }
        }
    }

    pub fn field(&mut self, key: FieldKey, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextField> {
        if let Some((f, _)) = self.fields.get(&key) {
            return f.clone();
        }
        let text = scene::slot_text(&self.doc, key.node, key.slot).unwrap_or_default();
        let style = scene::text_style(key.slot);
        let options = FieldOptions {
            align: match style.align {
                scene::Align::Left => TextAlign::Left,
                scene::Align::Center => TextAlign::Center,
                scene::Align::Right => TextAlign::Right,
            },
            valign: VAlign::Center,
            wrap: style.wrap,
            multiline: matches!(key.slot, Slot::Label | Slot::Condition(_)),
            autofit_min: style.autofit_min.map(|v| v as f32),
            ..Default::default()
        };
        let field = cx.new(|cx| TextField::new(text, options, window, cx));
        let sub = cx.subscribe_in(&field, window, move |this, field, ev: &TextFieldEvent, window, cx| {
            this.on_field_event(key, field, ev, window, cx);
        });
        self.fields.insert(key, (field.clone(), sub));
        field
    }

    fn on_field_event(
        &mut self,
        key: FieldKey,
        field: &Entity<TextField>,
        ev: &TextFieldEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match ev {
            TextFieldEvent::Focused => {
                if self.editing.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.editing = Some((key, self.doc.clone()));
                }
                self.context_menu = None;
            }
            TextFieldEvent::Edited => {
                let text = field.read(cx).text().to_owned();
                scene::set_slot_text(&mut self.doc, key.node, key.slot, &text);
                cx.notify();
            }
            TextFieldEvent::Committed => {
                let mut text = field.read(cx).text().to_owned();
                let is_si = self.doc.alternative(key.node).is_some_and(|a| !a.is_switch());
                text = match key.slot {
                    Slot::Label => model::rewrite::problem_label(&text),
                    Slot::Condition(_) if is_si => model::rewrite::si_condition(&text),
                    _ => text,
                };
                scene::set_slot_text(&mut self.doc, key.node, key.slot, &text);
                field.update(cx, |f, cx| f.set_text(&text, cx));
                if let Some((k, before)) = self.editing.take()
                    && k == key
                {
                    self.history.commit(before, &self.doc);
                }
                self.schedule_analysis(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Commit any field being edited and give the canvas the focus.
    pub fn end_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() || self.fields.values().any(|(f, _)| f.read(cx).is_focused(window)) {
            self.refocus(window, cx);
        }
    }

    pub fn editing_field(&self) -> Option<FieldKey> {
        self.editing.as_ref().map(|(k, _)| *k)
    }

    // ---------------------------------------------------------------------------
    // Selection and tools

    pub fn select_only(&mut self, id: NodeId) {
        self.selection = vec![id];
    }

    pub fn toggle_selected(&mut self, id: NodeId) {
        if let Some(i) = self.selection.iter().position(|s| *s == id) {
            self.selection.remove(i);
        } else {
            self.selection.push(id);
        }
    }

    pub fn is_selected(&self, id: NodeId) -> bool {
        self.selection.contains(&id)
    }

    pub fn select_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tool = tool;
        if tool != Tool::Link {
            self.link_source = None;
        }
        cx.notify();
    }

    pub fn set_zoom(&mut self, zoom: f64, anchor: Option<gpui::Point<Pixels>>, cx: &mut Context<Self>) {
        let zoom = (zoom * 100.0).round() / 100.0;
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let b = self.canvas_bounds.get();
        let anchor = anchor.unwrap_or(b.center());
        let before = self.to_model(anchor);
        self.zoom = zoom;
        let after = self.to_model(anchor);
        let s = self.scroll();
        self.set_scroll(VPoint::new(s.x + before.x - after.x, s.y + before.y - after.y));
        self.settings.zoom = zoom;
        self.settings.save();
        let shown = format!("{}%", (zoom * 100.0).round());
        self.zoom_field.update(cx, |f, cx| f.set_text(&shown, cx));
        cx.notify();
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom + 0.1, None, cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        self.set_zoom(self.zoom - 0.1, None, cx);
    }

    // ---------------------------------------------------------------------------
    // Hit testing

    pub fn hit(&self, p: VPoint, m: &dyn Measure) -> Hit {
        let node = scene::element_at(&self.doc, self.plan, p, m);
        let branch = node.and_then(|n| scene::branch_at(&self.doc, n, p));
        let slot = node.and_then(|n| scene::slot_at(&self.doc, n, p));
        Hit { node, branch, slot }
    }

    // ---------------------------------------------------------------------------
    // Mouse

    pub fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let had_menu = self.context_menu.take().is_some();
        let p = self.to_model(ev.position);
        self.mouse = p;
        if ev.button == MouseButton::Middle {
            self.drag = Some(Drag::Pan { last: ev.position });
            return;
        }
        // Clicking the canvas ends text editing.
        self.end_editing(window, cx);
        if had_menu && ev.button == MouseButton::Left {
            cx.notify();
            return;
        }
        let m = self.measure(window);
        let hit = self.hit(p, &m);
        if ev.button == MouseButton::Right {
            if let Some(n) = hit.node {
                if !self.is_selected(n) {
                    self.select_only(n);
                }
            } else {
                self.selection.clear();
            }
            self.open_context_menu(ev.position, hit, cx);
            cx.notify();
            return;
        }
        if ev.button != MouseButton::Left {
            return;
        }
        if ev.click_count >= 2
            && let Some(n) = hit.node
            && let Some(Kind::Loop(Loop { bounds: Some(_), .. })) = self.doc.node(n).map(|n| &n.kind)
            && hit.slot.is_none()
        {
            self.open_bounds_dialog(n, window, cx);
            return;
        }
        self.drag = Some(Drag::Pending {
            start: ev.position,
            hit,
            shift: ev.modifiers.shift,
            click_count: ev.click_count,
            button: ev.button,
        });
        cx.notify();
    }

    pub fn on_mouse_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.to_model(ev.position);
        self.mouse = p;
        let Some(drag) = self.drag.take() else {
            let hovered = if ev.pressed_button.is_none() { self.hit(p, &self.measure(window)).node } else { None };
            self.set_hovered(hovered, cx);
            return;
        };
        self.hovered = None;
        self.drag = Some(match drag {
            Drag::Pending { start, hit, shift, click_count, button } => {
                let d = ev.position - start;
                if f32::from(d.x).abs().max(f32::from(d.y).abs()) < DRAG_THRESHOLD {
                    Drag::Pending { start, hit, shift, click_count, button }
                } else if let Some(n) = hit.node {
                    if !self.is_selected(n) {
                        if shift {
                            self.selection.push(n);
                        } else {
                            self.select_only(n);
                        }
                    }
                    let origin = self.to_model(start);
                    let before = self.doc.clone();
                    for id in self.selection.clone() {
                        self.doc.raise(id);
                    }
                    let mut drag = Drag::Move { last: origin, before };
                    self.drag_move(&mut drag, p);
                    drag
                } else {
                    let base = if shift { self.selection.clone() } else { Vec::new() };
                    let start = self.to_model(start);
                    let mut drag = Drag::Rubber { start, current: p, base };
                    self.update_rubber(&mut drag, window);
                    drag
                }
            }
            mut drag @ Drag::Move { .. } => {
                self.drag_move(&mut drag, p);
                drag
            }
            Drag::Rubber { start, base, .. } => {
                let mut drag = Drag::Rubber { start, current: p, base };
                self.update_rubber(&mut drag, window);
                drag
            }
            Drag::Pan { last } => {
                let u = self.unit() as f64;
                let d = ev.position - last;
                let s = self.scroll();
                self.set_scroll(VPoint::new(s.x - f64::from(f32::from(d.x)) / u, s.y - f64::from(f32::from(d.y)) / u));
                Drag::Pan { last: ev.position }
            }
        });
        cx.notify();
    }

    pub fn set_hovered(&mut self, hovered: Option<NodeId>, cx: &mut Context<Self>) {
        if self.hovered != hovered {
            self.hovered = hovered;
            cx.notify();
        }
    }

    fn drag_move(&mut self, drag: &mut Drag, p: VPoint) {
        let Drag::Move { last, .. } = drag else { return };
        let (dx, dy) = (p.x - last.x, p.y - last.y);
        let moved = self.move_selection(dx, dy);
        last.x += moved.0;
        last.y += moved.1;
    }

    /// Move the selection, keeping it inside the positive quadrant
    /// (`Selection.moveAllSelectedElements`). Returns the applied offset.
    pub fn move_selection(&mut self, mut dx: f64, mut dy: f64) -> (f64, f64) {
        let ids: Vec<NodeId> = self.selection.clone();
        let (min_x, min_y) = ids
            .iter()
            .filter_map(|id| self.doc.node(*id))
            .fold((f64::INFINITY, f64::INFINITY), |(mx, my), n| (mx.min(n.x), my.min(n.y)));
        if min_x + dx < 0.0 && dx < 0.0 {
            dx = -min_x.max(0.0);
        }
        if min_y + dy < 0.0 && dy < 0.0 {
            dy = -min_y.max(0.0);
        }
        for id in ids {
            self.doc.move_by(id, dx, dy);
        }
        (dx, dy)
    }

    fn update_rubber(&mut self, drag: &mut Drag, window: &Window) {
        let Drag::Rubber { start, current, base } = drag else { return };
        let area = Rect::from_points(*start, *current);
        let m = self.measure(window);
        let mut sel = base.clone();
        for id in geometry::elements_in(&self.doc, self.plan, area, &m) {
            if !sel.contains(&id) {
                sel.push(id);
            }
        }
        self.selection = sel;
    }

    pub fn rubber_band(&self) -> Option<Rect> {
        match &self.drag {
            Some(Drag::Rubber { start, current, .. }) => Some(Rect::from_points(*start, *current)),
            _ => None,
        }
    }

    pub fn on_mouse_up(&mut self, ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        match drag {
            Drag::Pending { hit, shift, click_count, start, .. } => self.click(hit, shift, click_count, start, window, cx),
            Drag::Move { before, .. } => {
                self.after_change(before, cx);
            }
            Drag::Rubber { .. } | Drag::Pan { .. } => {}
        }
        let _ = ev;
        cx.notify();
    }

    fn click(&mut self, hit: Hit, shift: bool, click_count: usize, at: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.to_model(at);
        match self.tool {
            Tool::Create(ty) if hit.node.is_none() => {
                self.create_element(ty, p, window, cx);
                return;
            }
            Tool::Link => {
                self.link_click(hit, shift, cx);
                return;
            }
            _ => {}
        }
        let Some(node) = hit.node else {
            if !shift {
                self.selection.clear();
            }
            return;
        };
        if shift {
            self.toggle_selected(node);
            return;
        }
        self.select_only(node);
        if let Some(slot) = hit.slot {
            let key = FieldKey { node, slot };
            let field = self.field(key, window, cx);
            field.update(cx, |f, cx| {
                f.focus(window, cx);
                f.place_caret_at(at, click_count, cx);
            });
        }
    }

    /// Link tool click (`Editeur` mouseup handler with tool 0).
    fn link_click(&mut self, hit: Hit, shift: bool, cx: &mut Context<Self>) {
        let Some(node) = hit.node else {
            self.link_source = None;
            return;
        };
        // What was clicked: a condition (branch of an alternative) or an element.
        let target = match (self.doc.node(node).map(|n| &n.kind), hit.branch) {
            (Some(Kind::Alternative(_)), Some(b)) => ParentRef::new(node, b),
            (Some(Kind::Alternative(_)), None) => ParentRef::new(node, usize::MAX),
            _ => ParentRef::new(node, 0),
        };
        let decomposable = |doc: &Document, r: ParentRef| -> bool {
            match doc.node(r.node).map(|n| &n.kind) {
                Some(Kind::Problem(p)) => p.subplan.is_none(),
                Some(Kind::Loop(_)) => true,
                Some(Kind::Alternative(_)) => r.branch != usize::MAX,
                _ => false,
            }
        };
        let Some(source) = self.link_source else {
            if decomposable(&self.doc, target) {
                self.link_source = Some(target);
            }
            return;
        };
        if source == target {
            self.link_source = None;
            return;
        }
        if source.node == target.node && target.branch != usize::MAX {
            // Another condition of the same structure: move the pointer.
            self.link_source = Some(target);
            return;
        }
        let sy = self.doc.node(source.node).map_or(0.0, |n| n.y);
        let ty = self.doc.node(target.node).map_or(0.0, |n| n.y);
        let (parent, child) = if sy < ty { (source, target) } else { (target, source) };
        if decomposable(&self.doc, parent) {
            let child = child.node;
            self.apply(cx, |this| {
                this.doc.link(parent, child);
            });
        }
        if !shift {
            self.link_source = None;
        }
    }

    pub fn create_element(&mut self, ty: ElementType, at: VPoint, window: &mut Window, cx: &mut Context<Self>) {
        let m = self.measure(window);
        let kind = ty.new_kind();
        let (w, h) = geometry::size(&kind, &m);
        let h = if matches!(kind, Kind::Problem(_)) { geometry::PROBLEM_LOGICAL_HEIGHT } else { h };
        let plan = self.plan;
        let mut created = None;
        self.apply(cx, |this| {
            created = Some(this.doc.add_node(plan, at.x - w / 2.0, at.y - h / 2.0, kind));
        });
        if ty == ElementType::BoundedLoop
            && let Some(id) = created
        {
            self.open_bounds_dialog(id, window, cx);
        }
    }

    pub fn on_scroll(&mut self, ev: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let delta = ev.delta.pixel_delta(px(20.));
        if ev.modifiers.platform || ev.modifiers.control {
            let dy = f32::from(delta.y);
            if dy != 0.0 {
                let factor = (1.0 + (dy as f64) * 0.002).clamp(0.5, 1.5);
                self.set_zoom(self.zoom * factor, Some(ev.position), cx);
            }
            return;
        }
        let u = self.unit() as f64;
        let s = self.scroll();
        let (mut dx, dy) = (f64::from(f32::from(delta.x)), f64::from(f32::from(delta.y)));
        let mut dyy = dy;
        if ev.modifiers.shift && dx == 0.0 {
            dx = dy;
            dyy = 0.0;
        }
        self.set_scroll(VPoint::new(s.x - dx / u, s.y - dyy / u));
        cx.notify();
    }

    // ---------------------------------------------------------------------------
    // Element controls

    pub fn add_condition(&mut self, alt: NodeId, index: Option<usize>, cx: &mut Context<Self>) {
        self.apply(cx, |this| this.doc.insert_condition(alt, index));
    }

    pub fn remove_condition(&mut self, alt: NodeId, index: Option<usize>, cx: &mut Context<Self>) {
        self.apply(cx, |this| {
            match index {
                Some(i) => this.doc.remove_condition(alt, i),
                None => this.doc.remove_last_empty_condition(alt),
            };
        });
    }

    pub fn shift_condition(&mut self, alt: NodeId, index: usize, dir: isize, cx: &mut Context<Self>) {
        self.apply(cx, |this| {
            this.doc.shift_condition(alt, index, dir);
        });
    }

    pub fn open_subplan(&mut self, problem: NodeId, cx: &mut Context<Self>) {
        if let Some(plan) = self.doc.problem(problem).and_then(|p| p.subplan) {
            self.plan = plan;
            self.selection.clear();
            self.link_source = None;
            cx.notify();
        }
    }

    pub fn close_plan(&mut self, cx: &mut Context<Self>) {
        let owner_plan = self
            .doc
            .plan(self.plan)
            .and_then(|p| p.owner)
            .and_then(|o| self.doc.node(o))
            .map(|n| n.plan);
        if let Some(plan) = owner_plan {
            self.plan = plan;
            self.selection.clear();
            self.link_source = None;
            cx.notify();
        }
    }

    pub fn go_to_plan(&mut self, plan: PlanId, cx: &mut Context<Self>) {
        if self.doc.plan(plan).is_some() {
            self.plan = plan;
            self.selection.clear();
            self.link_source = None;
            cx.notify();
        }
    }

    // ---------------------------------------------------------------------------
    // Edit commands

    pub fn delete_selection(&mut self, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        let ids = self.selection.clone();
        self.apply(cx, |this| {
            for id in ids {
                this.doc.delete(id);
            }
            this.selection.clear();
        });
    }

    pub fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        let m = self.measure(window);
        let json = model::clipboard::copy_json(&self.doc, &self.selection, &m);
        let text = serde_json::to_string(&json).unwrap_or_default();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    pub fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(window, cx);
        self.delete_selection(cx);
    }

    pub fn paste(&mut self, at: Option<VPoint>, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
        let Some(items) = model::clipboard::parse_clipboard(&text) else { return };
        self.insert_json(&items, at.unwrap_or(self.mouse), cx);
    }

    /// Insert an element array positioned relative to `at` and select it.
    pub fn insert_json(&mut self, items: &[serde_json::Value], at: VPoint, cx: &mut Context<Self>) {
        let plan = self.plan;
        let mut created = Vec::new();
        self.apply(cx, |this| {
            created = this.doc.paste_json(plan, items, at.x, at.y);
        });
        self.selection = created;
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selection = self.doc.plan_elements(self.plan);
        cx.notify();
    }

    pub fn nudge(&mut self, dx: f64, dy: f64, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        self.apply(cx, |this| {
            this.move_selection(dx, dy);
        });
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() || self.dialog.take().is_some() {
            cx.notify();
            return;
        }
        if self.link_source.take().is_some() {
            cx.notify();
            return;
        }
        self.selection.clear();
        cx.notify();
    }

    pub fn selected_roots(&self) -> Vec<NodeId> {
        let set: HashSet<NodeId> = self.selection.iter().copied().collect();
        self.selection
            .iter()
            .copied()
            .filter(|id| self.doc.node(*id).is_some_and(|n| n.parent.is_none_or(|p| !set.contains(&p.node))))
            .collect()
    }
}
