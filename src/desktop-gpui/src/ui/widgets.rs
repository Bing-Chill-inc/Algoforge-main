//! Small styled building blocks shared by panels and dialogs.

use gpui::{App, Div, ElementId, Entity, Hsla, MouseButton, SharedString, Stateful, Svg, TextAlign, Window, div, prelude::*, px, svg};

use crate::assets::UiIcon;

use crate::theme::Theme;
use crate::ui::text_field::{FieldOptions, TextField};

/// A boxed single- or multi-line input.
pub fn new_input(
    text: impl Into<String>,
    placeholder: &str,
    multiline: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextField> {
    let text = text.into();
    let placeholder: SharedString = placeholder.to_owned().into();
    cx.new(|cx| {
        TextField::new(
            text,
            FieldOptions {
                align: TextAlign::Left,
                valign: if multiline { crate::ui::text_field::VAlign::Top } else { crate::ui::text_field::VAlign::Center },
                wrap: multiline,
                multiline,
                always_interactive: true,
                tab_stop: true,
                placeholder,
                ..Default::default()
            },
            window,
            cx,
        )
    })
}

/// Frame around an input.
pub fn input_box(field: &Entity<TextField>, theme: &Theme, error: bool, height: f32) -> Div {
    div()
        .h(px(height))
        .px_2()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(if error { theme.error } else { theme.border })
        .bg(theme.bg)
        .text_color(theme.fg)
        .text_size(px(14.))
        .child(field.clone())
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, theme: &Theme, primary: bool) -> Stateful<Div> {
    let (bg, fg) = if primary { (theme.title, theme.bg) } else { (theme.bg_secondary, theme.fg) };
    let hover = if primary { theme.fg_forward } else { theme.border };
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px_3()
        .rounded_md()
        .border_1()
        .border_color(if primary { bg } else { theme.border })
        .bg(bg)
        .text_color(fg)
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(label.into())
}

pub fn label(text: impl Into<SharedString>, theme: &Theme) -> Div {
    div().text_size(px(13.)).text_color(theme.fg).child(text.into())
}

/// An interface icon tinted with `color`.
pub fn icon(icon: UiIcon, size: f32, color: Hsla) -> Svg {
    svg().path(icon.path()).flex_none().size(px(size)).text_color(color)
}

/// A square icon button; `active` fills it with the accent colour.
pub fn icon_button(id: impl Into<ElementId>, ui_icon: UiIcon, theme: &Theme, active: bool, size: f32) -> Stateful<Div> {
    let hover: Hsla = theme.fg_semi_transparent;
    let glyph = (size * if size >= 36. { 0.6 } else { 0.5 }).round();
    div()
        .id(id.into())
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size * 0.25))
        .cursor_pointer()
        .when(active, |d| d.bg(theme.title))
        .when(!active, move |d| d.hover(move |s| s.bg(hover)))
        .child(icon(ui_icon, glyph, if active { theme.bg } else { theme.fg }))
}

/// Part of a custom title bar that moves the window when dragged and zooms it
/// on double-click.
pub fn drag_area() -> Div {
    div().h_full().on_mouse_down(MouseButton::Left, |ev, window, _| {
        if ev.click_count >= 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

/// A floating rounded surface (dock, zoom control, popovers).
pub fn floating(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.bg_secondary)
        .shadow_lg()
}
