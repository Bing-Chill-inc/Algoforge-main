//! In-place editable text, the equivalent of the web editor's `contenteditable`
//! fields. A `TextField` paints exactly like a label (same font, colour and
//! alignment, no box) and becomes editable when focused: caret placement by click,
//! drag and double-click selection, keyboard navigation, clipboard, IME and a
//! field-local undo stack.
//!
//! The owner sizes the field (it fills its parent) and sets the font through the
//! inherited text style; with `autofit`, the font shrinks until the text fits, like
//! the web editor's `adjustFontSize`.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine, SharedString, Style, Subscription, TextAlign, TextRun,
    UTF16Selection, UnderlineStyle, Window, actions, div, fill, point, prelude::*, px, relative, size,
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_field,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteWordRight,
        Left,
        Right,
        Up,
        Down,
        WordLeft,
        WordRight,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        SelectWordLeft,
        SelectWordRight,
        SelectAll,
        Home,
        End,
        SelectHome,
        SelectEnd,
        Enter,
        Newline,
        Escape,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        ShowCharacterPalette,
        FocusNext,
        FocusPrev,
    ]
);

pub const CONTEXT: &str = "TextField";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("alt-backspace", DeleteWordLeft, c),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, c),
        KeyBinding::new("alt-delete", DeleteWordRight, c),
        KeyBinding::new("ctrl-delete", DeleteWordRight, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("ctrl-left", WordLeft, c),
        KeyBinding::new("ctrl-right", WordRight, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, c),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, c),
        KeyBinding::new("home", Home, c),
        KeyBinding::new("end", End, c),
        KeyBinding::new("cmd-left", Home, c),
        KeyBinding::new("cmd-right", End, c),
        KeyBinding::new("shift-home", SelectHome, c),
        KeyBinding::new("shift-end", SelectEnd, c),
        KeyBinding::new("cmd-shift-left", SelectHome, c),
        KeyBinding::new("cmd-shift-right", SelectEnd, c),
        KeyBinding::new("enter", Enter, c),
        KeyBinding::new("shift-enter", Newline, c),
        KeyBinding::new("escape", Escape, c),
        KeyBinding::new("tab", FocusNext, c),
        KeyBinding::new("shift-tab", FocusPrev, c),
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("ctrl-a", SelectAll, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("ctrl-c", Copy, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("ctrl-x", Cut, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("ctrl-v", Paste, c),
        KeyBinding::new("cmd-z", Undo, c),
        KeyBinding::new("ctrl-z", Undo, c),
        KeyBinding::new("cmd-shift-z", Redo, c),
        KeyBinding::new("cmd-y", Redo, c),
        KeyBinding::new("ctrl-y", Redo, c),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
    ]);
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextFieldEvent {
    /// The text changed (every keystroke).
    Edited,
    /// Editing ended: focus left the field, or Enter/Escape was pressed.
    Committed,
    /// The field gained focus.
    Focused,
    /// Enter was pressed (emitted before `Committed`).
    Submitted,
    /// Escape was pressed (emitted before `Committed`).
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VAlign {
    Top,
    Center,
}

#[derive(Clone, Debug)]
pub struct FieldOptions {
    pub align: TextAlign,
    pub valign: VAlign,
    /// Wrap lines at the field's width.
    pub wrap: bool,
    /// Shift+Enter inserts a newline (Enter always commits).
    pub multiline: bool,
    /// Shrink the font down to this fraction of the inherited size until it fits.
    pub autofit_min: Option<f32>,
    pub max_len: Option<usize>,
    pub placeholder: SharedString,
    pub placeholder_color: Option<Hsla>,
    pub selection_color: Hsla,
    pub caret_color: Hsla,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Keep the field interactive (I-beam, click to edit) even when unfocused.
    /// Canvas fields leave this off: the editor decides when a click edits.
    pub always_interactive: bool,
    /// Reachable with Tab / Shift-Tab (form inputs); selects its text when tabbed into.
    pub tab_stop: bool,
}

impl Default for FieldOptions {
    fn default() -> Self {
        Self {
            align: TextAlign::Left,
            valign: VAlign::Center,
            wrap: true,
            multiline: false,
            autofit_min: None,
            max_len: None,
            placeholder: SharedString::default(),
            placeholder_color: None,
            selection_color: gpui::hsla(0.6, 0.9, 0.55, 0.35),
            caret_color: gpui::hsla(0.6, 0.9, 0.5, 1.0),
            line_height: 1.2,
            always_interactive: false,
            tab_stop: false,
        }
    }
}

struct Row {
    range: Range<usize>,
    line: ShapedLine,
    origin: Point<Pixels>,
}

#[derive(Default)]
struct Layout {
    rows: Vec<Row>,
    line_height: Pixels,
}

impl Layout {
    fn row_for_index(&self, index: usize) -> Option<usize> {
        if self.rows.is_empty() {
            return None;
        }
        Some(self.rows.iter().rposition(|r| r.range.start <= index).unwrap_or(0))
    }

    fn position_for_index(&self, index: usize) -> Option<Point<Pixels>> {
        let row = &self.rows[self.row_for_index(index)?];
        let local = index.min(row.range.end) - row.range.start;
        Some(point(row.origin.x + row.line.x_for_index(local), row.origin.y))
    }

    fn index_for_point(&self, p: Point<Pixels>) -> usize {
        let Some(first) = self.rows.first() else { return 0 };
        let mut row_ix = ((p.y - first.origin.y) / self.line_height).floor() as isize;
        row_ix = row_ix.clamp(0, self.rows.len() as isize - 1);
        let row = &self.rows[row_ix as usize];
        row.range.start + row.line.closest_index_for_x(p.x - row.origin.x).min(row.range.len())
    }

    fn width(&self) -> Pixels {
        self.rows.iter().map(|r| r.line.width()).fold(px(0.), |a, b| a.max(b))
    }
}

pub struct TextField {
    focus_handle: FocusHandle,
    text: String,
    selected: Range<usize>,
    reversed: bool,
    marked: Option<Range<usize>>,
    pub options: FieldOptions,
    layout: Option<Layout>,
    selecting: bool,
    /// Word or line granularity of a drag started by a double/triple click.
    drag_origin: Option<Range<usize>>,
    undo_stack: Vec<(String, Range<usize>)>,
    redo_stack: Vec<(String, Range<usize>)>,
    /// Cached auto-fit result: (text, width, height, max font) → font size.
    fit_cache: Option<(String, Pixels, Pixels, Pixels, Pixels)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextField {
    pub fn new(text: impl Into<String>, options: FieldOptions, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(options.tab_stop);
        let subscriptions = vec![
            cx.on_blur(&focus_handle, window, |this, _window, cx| {
                this.selecting = false;
                this.marked = None;
                cx.emit(TextFieldEvent::Committed);
                cx.notify();
            }),
            cx.on_focus(&focus_handle, window, |this, _window, cx| {
                // Tabbed into (not clicked): select everything, like an HTML input.
                if this.options.tab_stop && !this.selecting {
                    this.selected = 0..this.text.len();
                    this.reversed = false;
                }
                cx.emit(TextFieldEvent::Focused);
                cx.notify();
            }),
        ];
        Self {
            focus_handle,
            text: text.into(),
            selected: 0..0,
            reversed: false,
            marked: None,
            options,
            layout: None,
            selecting: false,
            drag_origin: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            fit_cache: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replace the content from outside (model change, undo…). Keeps the caret in
    /// range and clears the field-local undo stack.
    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.text == text {
            return;
        }
        self.text = text.to_owned();
        let len = self.text.len();
        self.selected = self.selected.start.min(len)..self.selected.end.min(len);
        while !self.text.is_char_boundary(self.selected.start) {
            self.selected.start -= 1;
        }
        while !self.text.is_char_boundary(self.selected.end) {
            self.selected.end -= 1;
        }
        self.marked = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.notify();
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Width of the laid out text, from the last paint.
    pub fn content_width(&self) -> Option<Pixels> {
        self.layout.as_ref().map(Layout::width)
    }

    /// Place the caret at a window position (a click that starts editing).
    pub fn place_caret_at(&mut self, position: Point<Pixels>, click_count: usize, cx: &mut Context<Self>) {
        let index = self.layout.as_ref().map_or(self.text.len(), |l| l.index_for_point(position));
        self.select_by_click(index, click_count);
        cx.notify();
    }

    pub fn select_all_text(&mut self, cx: &mut Context<Self>) {
        self.selected = 0..self.text.len();
        self.reversed = false;
        cx.notify();
    }

    pub fn move_caret_to_end(&mut self, cx: &mut Context<Self>) {
        self.selected = self.text.len()..self.text.len();
        cx.notify();
    }

    fn select_by_click(&mut self, index: usize, click_count: usize) {
        let range = match click_count {
            0 | 1 => index..index,
            2 => self.word_range(index),
            _ => self.line_range(index),
        };
        self.selected = range.clone();
        self.reversed = false;
        self.drag_origin = (click_count > 1).then_some(range);
    }

    fn word_range(&self, index: usize) -> Range<usize> {
        for (start, word) in self.text.split_word_bound_indices() {
            let end = start + word.len();
            if index >= start && index < end || index == end && end == self.text.len() {
                return start..end;
            }
        }
        index..index
    }

    fn line_range(&self, index: usize) -> Range<usize> {
        let start = self.text[..index].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[index..].find('\n').map_or(self.text.len(), |i| index + i);
        start..end
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.text.grapheme_indices(true).rev().find_map(|(i, _)| (i < offset).then_some(i)).unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.text.grapheme_indices(true).find_map(|(i, _)| (i > offset).then_some(i)).unwrap_or(self.text.len())
    }

    fn previous_word(&self, offset: usize) -> usize {
        let mut last = 0;
        for (start, word) in self.text.split_word_bound_indices() {
            if start >= offset {
                break;
            }
            if !word.trim().is_empty() {
                last = start;
            }
        }
        last
    }

    fn next_word(&self, offset: usize) -> usize {
        for (start, word) in self.text.split_word_bound_indices() {
            let end = start + word.len();
            if end > offset && !word.trim().is_empty() {
                return end;
            }
        }
        self.text.len()
    }

    fn vertical(&self, offset: usize, delta: isize) -> usize {
        let Some(layout) = &self.layout else { return offset };
        let Some(row) = layout.row_for_index(offset) else { return offset };
        let target = row as isize + delta;
        if target < 0 {
            return 0;
        }
        if target as usize >= layout.rows.len() {
            return self.text.len();
        }
        let Some(pos) = layout.position_for_index(offset) else { return offset };
        layout.index_for_point(point(pos.x, pos.y + layout.line_height * delta as f32 + layout.line_height / 2.))
    }

    fn push_undo(&mut self) {
        self.undo_stack.push((self.text.clone(), self.selected.clone()));
        if self.undo_stack.len() > 200 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Replace `range` with `new_text` (respecting `max_len`), as typed by the user.
    fn edit(&mut self, range: Range<usize>, new_text: &str, cx: &mut Context<Self>) -> usize {
        let mut new_text = new_text.to_owned();
        if !self.options.multiline {
            new_text = new_text.replace(['\n', '\r'], " ");
        }
        if let Some(max) = self.options.max_len {
            let remaining = max.saturating_sub(self.text.chars().count() - self.text[range.clone()].chars().count());
            if new_text.chars().count() > remaining {
                new_text = new_text.chars().take(remaining).collect();
            }
        }
        self.push_undo();
        self.text.replace_range(range.clone(), &new_text);
        cx.emit(TextFieldEvent::Edited);
        cx.notify();
        range.start + new_text.len()
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let prev = self.previous_boundary(self.cursor());
            self.select_to(prev, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let next = self.next_boundary(self.cursor());
            self.select_to(next, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let prev = self.previous_word(self.cursor());
            self.select_to(prev, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            let next = self.next_word(self.cursor());
            self.select_to(next, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() { self.previous_boundary(self.cursor()) } else { self.selected.start };
        self.move_to(target, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let target = if self.selected.is_empty() { self.next_boundary(self.cursor()) } else { self.selected.end };
        self.move_to(target, cx);
    }

    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(self.cursor(), -1);
        self.move_to(target, cx);
    }

    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(self.cursor(), 1);
        self.move_to(target, cx);
    }

    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.previous_word(self.cursor());
        self.move_to(target, cx);
    }

    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.next_word(self.cursor());
        self.move_to(target, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.previous_boundary(self.cursor());
        self.select_to(target, cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.next_boundary(self.cursor());
        self.select_to(target, cx);
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(self.cursor(), -1);
        self.select_to(target, cx);
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.vertical(self.cursor(), 1);
        self.select_to(target, cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.previous_word(self.cursor());
        self.select_to(target, cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.next_word(self.cursor());
        self.select_to(target, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all_text(cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_range(self.cursor()).start;
        self.move_to(target, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_range(self.cursor()).end;
        self.move_to(target, cx);
    }

    fn select_home(&mut self, _: &SelectHome, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_range(self.cursor()).start;
        self.select_to(target, cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _: &mut Window, cx: &mut Context<Self>) {
        let target = self.line_range(self.cursor()).end;
        self.select_to(target, cx);
    }

    fn enter(&mut self, _: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextFieldEvent::Submitted);
        self.commit(window, cx);
    }

    fn escape(&mut self, _: &Escape, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TextFieldEvent::Cancelled);
        self.commit(window, cx);
    }

    /// End editing: the field loses focus, which emits `Committed`.
    pub fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.blur(cx);
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if self.options.multiline {
            self.replace_text_in_range(None, "\n", window, cx);
        } else {
            self.commit(window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_owned()));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        match self.undo_stack.pop() {
            Some((text, sel)) => {
                self.redo_stack.push((std::mem::replace(&mut self.text, text), self.selected.clone()));
                self.selected = sel;
                cx.emit(TextFieldEvent::Edited);
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        match self.redo_stack.pop() {
            Some((text, sel)) => {
                self.undo_stack.push((std::mem::replace(&mut self.text, text), self.selected.clone()));
                self.selected = sel;
                cx.emit(TextFieldEvent::Edited);
                cx.notify();
            }
            None => cx.propagate(),
        }
    }

    fn show_character_palette(&mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>) {
        window.show_character_palette();
    }

    fn on_mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_focused(window) && !self.options.always_interactive {
            // Canvas fields: the editor decides whether the press edits or drags.
            return;
        }
        cx.stop_propagation();
        if !self.is_focused(window) {
            self.focus(window, cx);
        }
        self.selecting = true;
        let index = self.layout.as_ref().map_or(self.text.len(), |l| l.index_for_point(event.position));
        if event.modifiers.shift {
            self.select_to(index, cx);
        } else {
            self.select_by_click(index, event.click_count);
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
        self.drag_origin = None;
    }

    fn on_mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            return;
        }
        let index = self.layout.as_ref().map_or(self.text.len(), |l| l.index_for_point(event.position));
        if let Some(origin) = self.drag_origin.clone() {
            let unit = if !self.selected.is_empty() && self.text[origin.clone()].contains('\n') {
                self.line_range(index)
            } else {
                self.word_range(index)
            };
            let start = origin.start.min(unit.start);
            let end = origin.end.max(unit.end);
            self.reversed = unit.start < origin.start;
            self.selected = start..end;
            cx.notify();
        } else {
            self.select_to(index, cx);
        }
    }

    fn utf16_to_utf8(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.text.chars() {
            if utf16 >= offset {
                break;
            }
            utf16 += ch.len_utf16();
            utf8 += ch.len_utf8();
        }
        utf8
    }

    fn utf8_to_utf16(&self, offset: usize) -> usize {
        let mut utf8 = 0;
        let mut utf16 = 0;
        for ch in self.text.chars() {
            if utf8 >= offset {
                break;
            }
            utf8 += ch.len_utf8();
            utf16 += ch.len_utf16();
        }
        utf16
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf8_to_utf16(r.start)..self.utf8_to_utf16(r.end)
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.utf16_to_utf8(r.start)..self.utf16_to_utf8(r.end)
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.text[range].to_owned())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn set_selected_text_range(&mut self, range_utf16: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = self.range_from_utf16(&range_utf16);
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let end = self.edit(range, new_text, cx);
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        let end = self.edit(range.clone(), new_text, cx);
        let inserted = range.start..end;
        self.marked = (!inserted.is_empty()).then_some(inserted.clone());
        let start16 = self.utf8_to_utf16(range.start);
        let len16 = self.text[inserted.clone()].encode_utf16().count();
        self.selected = new_selected_range_utf16
            .map(|s| self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16))))
            .unwrap_or(end..end);
        self.reversed = false;
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = self.range_from_utf16(&range_utf16);
        let start = layout.position_for_index(range.start)?;
        let end = layout.position_for_index(range.end)?;
        Some(Bounds::from_corners(start, point(end.x.max(start.x + px(1.)), end.y + layout.line_height)))
    }

    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        Some(self.utf8_to_utf16(layout.index_for_point(p)))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let interactive = self.is_focused(window) || self.options.always_interactive;
        div()
            .id("text-field")
            .size_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .when(interactive, |d| d.cursor(CursorStyle::IBeam))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_word_right))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_home))
            .on_action(cx.listener(Self::select_end))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::escape))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                if this.options.tab_stop {
                    window.focus_next(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FocusPrev, window, cx| {
                if this.options.tab_stop {
                    window.focus_prev(cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .child(TextElement { field: cx.entity() })
    }
}

struct TextElement {
    field: Entity<TextField>,
}

struct Prepaint {
    rows: Vec<(ShapedLine, Point<Pixels>)>,
    quads: Vec<gpui::PaintQuad>,
    caret: Option<gpui::PaintQuad>,
    layout: Layout,
}

/// Split `text` into visual rows wrapped at `width`.
fn layout_rows(
    text: &str,
    font: &gpui::Font,
    font_size: Pixels,
    wrap: Option<Pixels>,
    runs_for: &dyn Fn(Range<usize>) -> Vec<TextRun>,
    window: &mut Window,
    cx: &App,
) -> Vec<(Range<usize>, ShapedLine)> {
    let mut rows = Vec::new();
    let mut line_start = 0;
    for hard in text.split('\n') {
        let mut starts = vec![0usize];
        if let Some(width) = wrap
            && !hard.is_empty()
        {
            let mut wrapper = cx.text_system().line_wrapper(font.clone(), font_size);
            let fragments = [gpui::LineFragment::text(hard)];
            for b in wrapper.wrap_line(&fragments, width, gpui::IndentAdjustment::NoIndent) {
                starts.push(b.ix);
            }
        }
        starts.push(hard.len());
        for pair in starts.windows(2) {
            let range = line_start + pair[0]..line_start + pair[1];
            let slice: SharedString = text[range.clone()].to_owned().into();
            let line = window.text_system().shape_line(slice, font_size, &runs_for(range.clone()), None);
            rows.push((range, line));
        }
        line_start += hard.len() + 1;
    }
    rows
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepaint {
        let field = self.field.read(cx);
        let focused = field.focus_handle.is_focused(window);
        let style = window.text_style();
        let font = style.font();
        let max_size = style.font_size.to_pixels(window.rem_size());
        let opts = field.options.clone();
        let text = field.text.clone();
        let marked = field.marked.clone();
        let selected = field.selected.clone();
        let cursor = field.cursor();

        let show_placeholder = text.is_empty() && !opts.placeholder.is_empty();
        let display: String = if show_placeholder { opts.placeholder.to_string() } else { text.clone() };
        let color = if show_placeholder {
            opts.placeholder_color.unwrap_or(style.color.opacity(0.4))
        } else {
            style.color
        };
        let wrap = opts.wrap.then_some(bounds.size.width.max(px(1.)));
        let runs_for = |range: Range<usize>| -> Vec<TextRun> {
            let base = TextRun {
                len: range.len(),
                font: font.clone(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            match &marked {
                Some(m) if !show_placeholder && m.start < range.end && m.end > range.start => {
                    let ms = m.start.max(range.start) - range.start;
                    let me = m.end.min(range.end) - range.start;
                    [
                        TextRun { len: ms, ..base.clone() },
                        TextRun {
                            len: me - ms,
                            underline: Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }),
                            ..base.clone()
                        },
                        TextRun { len: range.len() - me, ..base },
                    ]
                    .into_iter()
                    .filter(|r| r.len > 0)
                    .collect()
                }
                _ => vec![base],
            }
        };

        // Auto-fit: largest size (by 1/15 steps of the range) whose text fits.
        let mut font_size = max_size;
        if let Some(min_ratio) = opts.autofit_min {
            let cached = field.fit_cache.as_ref().and_then(|(t, w, h, m, s)| {
                (t == &display && *w == bounds.size.width && *h == bounds.size.height && *m == max_size).then_some(*s)
            });
            font_size = match cached {
                Some(s) => s,
                None => {
                    let min = max_size * min_ratio;
                    let step = (max_size - min) / 15.;
                    let mut size = max_size;
                    loop {
                        let rows = layout_rows(&display, &font, size, wrap, &runs_for, window, cx);
                        let height = size * opts.line_height * rows.len() as f32;
                        let widest = rows.iter().map(|(_, l)| l.width()).fold(px(0.), |a, b| a.max(b));
                        if (height <= bounds.size.height && widest <= bounds.size.width + px(0.5)) || size - step < min {
                            break;
                        }
                        size -= step;
                    }
                    let entry = (display.clone(), bounds.size.width, bounds.size.height, max_size, size);
                    self.field.update(cx, |f, _| f.fit_cache = Some(entry));
                    size
                }
            };
        }
        let line_height = font_size * opts.line_height;
        let shaped = layout_rows(&display, &font, font_size, wrap, &runs_for, window, cx);
        let total = line_height * shaped.len() as f32;
        let top = match opts.valign {
            VAlign::Top => bounds.top(),
            VAlign::Center => bounds.top() + (bounds.size.height - total) / 2.,
        };
        let mut rows = Vec::new();
        let mut paint_rows = Vec::new();
        for (i, (range, line)) in shaped.into_iter().enumerate() {
            let x = match opts.align {
                TextAlign::Left => bounds.left(),
                TextAlign::Center => bounds.left() + (bounds.size.width - line.width()) / 2.,
                TextAlign::Right => bounds.right() - line.width(),
            };
            let origin = point(x, top + line_height * i as f32);
            paint_rows.push((line.clone(), origin));
            let range = if show_placeholder { 0..0 } else { range };
            rows.push(Row { range, line, origin });
        }
        if show_placeholder {
            rows.truncate(1);
            if let Some(r) = rows.first_mut() {
                r.line = window.text_system().shape_line(SharedString::default(), font_size, &[], None);
                r.origin.x = match opts.align {
                    TextAlign::Left => bounds.left(),
                    TextAlign::Center => bounds.left() + bounds.size.width / 2.,
                    TextAlign::Right => bounds.right(),
                };
            }
        }
        let layout = Layout { rows, line_height };

        let mut quads = Vec::new();
        let mut caret = None;
        if focused {
            if selected.is_empty() {
                if let Some(p) = layout.position_for_index(cursor) {
                    caret = Some(fill(
                        Bounds::new(p, size(px(1.5).max(font_size / 12.), line_height)),
                        opts.caret_color,
                    ));
                }
            } else {
                for row in &layout.rows {
                    let s = selected.start.max(row.range.start);
                    let e = selected.end.min(row.range.end);
                    let spans_newline = selected.end > row.range.end && selected.start <= row.range.end;
                    if s > e || (s == e && !spans_newline) {
                        continue;
                    }
                    let x0 = row.origin.x + row.line.x_for_index(s - row.range.start);
                    let mut x1 = row.origin.x + row.line.x_for_index(e - row.range.start);
                    if spans_newline {
                        x1 += font_size / 3.;
                    }
                    quads.push(fill(
                        Bounds::from_corners(point(x0, row.origin.y), point(x1, row.origin.y + line_height)),
                        opts.selection_color,
                    ));
                }
            }
        }
        Prepaint { rows: paint_rows, quads, caret, layout }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        prepaint: &mut Prepaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus_handle.clone();
        if focus.is_focused(window) {
            window.handle_input(&focus, ElementInputHandler::new(bounds, self.field.clone()), cx);
        }
        for q in prepaint.quads.drain(..) {
            window.paint_quad(q);
        }
        let line_height = prepaint.layout.line_height;
        for (line, origin) in prepaint.rows.drain(..) {
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
        }
        if let Some(c) = prepaint.caret.take() {
            window.paint_quad(c);
        }
        let layout = std::mem::take(&mut prepaint.layout);
        let width = layout.width();
        let changed = self.field.update(cx, |f, _| {
            let changed = f.layout.as_ref().is_some_and(|old| (old.width() - width).abs() > px(0.5));
            f.layout = Some(layout);
            changed
        });
        // The canvas places braces from `content_width`, read before this paint:
        // draw once more when the width moved (zoom, edits) so they follow.
        if changed {
            window.on_next_frame(|window, _| window.refresh());
        }
    }
}
