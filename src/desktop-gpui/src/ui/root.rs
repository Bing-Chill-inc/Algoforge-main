//! The editor window's root view: header bar, canvas, side panel and overlays.

use gpui::{
    AnyElement, Context, MouseButton, SharedString, Window, anchored, deferred, div, point, prelude::*, px,
};

use crate::model::*;
use crate::ui::editor::{Editor, Panel, Tool, ui_font};
use crate::assets::UiIcon;
use crate::ui::widgets::{drag_area, floating, icon, icon_button};

const TOOLS: [(Tool, UiIcon, &str, &str); 9] = [
    (Tool::Pointer, UiIcon::Pointer, "Pointeur", "⌘@"),
    (Tool::Link, UiIcon::Link, "Lien", "⌘1"),
    (Tool::Create(ElementType::Problem), UiIcon::Problem, "Problème", "⌘2"),
    (Tool::Create(ElementType::Procedure), UiIcon::Procedure, "Procédure", "⌘3"),
    (Tool::Create(ElementType::Si), UiIcon::Si, "Structure Si", "⌘4"),
    (Tool::Create(ElementType::Switch), UiIcon::Switch, "Structure Switch", "⌘5"),
    (Tool::Create(ElementType::UnboundedLoop), UiIcon::Loop, "Structure itérative", "⌘6"),
    (Tool::Create(ElementType::BoundedLoop), UiIcon::BoundedLoop, "Structure itérative bornée", "⌘7"),
    (Tool::Create(ElementType::Exit), UiIcon::Exit, "Condition de sortie", "⌘8"),
];

/// Height of the custom title bar; the traffic lights sit in its left end.
const TITLE_BAR_HEIGHT: f32 = 48.;

struct Tip {
    text: SharedString,
    shortcut: Option<SharedString>,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(gpui::black().opacity(0.85))
            .text_color(gpui::white())
            .text_size(px(12.))
            .child(self.text.clone())
            .children(self.shortcut.clone().map(|s| div().text_color(gpui::white().opacity(0.55)).child(s)))
    }
}

fn tooltip(text: &'static str) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    tooltip_with(text, None)
}

fn tooltip_with(text: &'static str, shortcut: Option<&'static str>) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView + 'static {
    move |_, cx| cx.new(|_| Tip { text: text.into(), shortcut: shortcut.map(Into::into) }).into()
}

impl Editor {
    /// Keep the window title ("AlgoForge - titre") and the edited marker in sync.
    fn sync_window_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = format!("AlgoForge - {}", self.title(cx));
        if title != self.last_window_title {
            window.set_window_title(&title);
            self.last_window_title = title;
        }
        window.set_window_edited(self.is_dirty());
    }

    /// Plan breadcrumb when inside a "décomposé ailleurs" sub-plan.
    fn render_breadcrumb(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme.clone();
        let path = self.doc.plan_path(self.plan);
        if path.len() < 2 {
            return None;
        }
        let mut crumbs = div().flex().flex_none().items_center().gap_1().text_size(px(13.));
        for (i, plan) in path.iter().copied().enumerate() {
            let name = match self.doc.plan(plan).and_then(|p| p.owner) {
                None => "Plan principal".to_owned(),
                Some(owner) => {
                    let label = self.doc.problem(owner).map(|p| p.label.trim().to_owned()).unwrap_or_default();
                    if label.is_empty() { "Sous-problème".to_owned() } else { label }
                }
            };
            if i > 0 {
                crumbs = crumbs.child(icon(UiIcon::ChevronRight, 12., theme.fg_forward));
            }
            let current = plan == self.plan;
            crumbs = crumbs.child(
                div()
                    .id(SharedString::from(format!("crumb-{plan}")))
                    .px_2()
                    .py(px(3.))
                    .rounded_md()
                    .max_w(px(180.))
                    .overflow_hidden()
                    .text_ellipsis()
                    .when(current, |d| d.bg(theme.fg_semi_transparent).text_color(theme.title))
                    .when(!current, |d| d.text_color(theme.fg_forward).cursor_pointer().hover(|s| s.bg(theme.fg_semi_transparent)))
                    .child(name)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.go_to_plan(plan, cx);
                        this.refocus(window, cx);
                    })),
            );
        }
        crumbs = crumbs.child(
            icon_button("close-plan", UiIcon::Close, &theme, false, 24.)
                .tooltip(tooltip("Fermer le sous-plan"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_plan(cx);
                    this.refocus(window, cx);
                })),
        );
        Some(crumbs.into_any_element())
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let sep = || div().flex_none().w(px(1.)).h(px(20.)).mx_1().bg(theme.border);

        let history = div()
            .flex()
            .flex_none()
            .items_center()
            .gap_0p5()
            .child(
                icon_button("undo", UiIcon::Undo, &theme, false, 32.)
                    .when(!self.history.can_undo(), |d| d.opacity(0.35))
                    .tooltip(tooltip_with("Annuler", Some("⌘Z")))
                    .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))),
            )
            .child(
                icon_button("redo", UiIcon::Redo, &theme, false, 32.)
                    .when(!self.history.can_redo(), |d| d.opacity(0.35))
                    .tooltip(tooltip_with("Rétablir", Some("⌘Y")))
                    .on_click(cx.listener(|this, _, window, cx| this.redo(window, cx))),
            )
            .child(
                icon_button("prettify", UiIcon::Prettify, &theme, false, 32.)
                    .tooltip(tooltip("Réorganiser la disposition"))
                    .on_click(cx.listener(|this, _, window, cx| this.prettify(window, cx))),
            );

        // Panel toggles (the exam mode keeps only the dictionary).
        let toggle = |id: &'static str, ui_icon: UiIcon, label: &'static str, active: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .px(px(10.))
                .rounded_lg()
                .text_size(px(13.))
                .cursor_pointer()
                .when(active, |d| d.bg(theme.title).text_color(theme.bg))
                .when(!active, |d| d.text_color(theme.fg).hover(|s| s.bg(theme.fg_semi_transparent)))
                .child(icon(ui_icon, 15., if active { theme.bg } else { theme.fg }))
                .child(label)
        };
        let mut panels = div().flex().flex_none().items_center().gap_1();
        if !self.exam {
            panels = panels.child(
                toggle("toggle-library", UiIcon::Library, "Bibliothèque", self.panel == Some(Panel::Library))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Library, cx))),
            );
        }
        panels = panels.child(
            toggle("toggle-dictionary", UiIcon::Dictionary, "Dictionnaire", self.panel == Some(Panel::Dictionary))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Dictionary, cx))),
        );
        if !self.exam {
            let (errors, warnings) = self.anomaly_counts();
            let active = self.panel == Some(Panel::Anomalies);
            let detection = self.anomaly_detection_active();
            let badge = |n: usize, color: gpui::Hsla| {
                div()
                    .h(px(18.))
                    .min_w(px(18.))
                    .px(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(color)
                    .text_color(theme.bg)
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(n.to_string())
            };
            panels = panels.child(
                toggle("toggle-anomalies", UiIcon::Anomalies, "Anomalies", active)
                    .when(detection && errors > 0, |d| d.child(badge(errors, theme.error)))
                    .when(detection && warnings > 0, |d| d.child(badge(warnings, theme.warning)))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Anomalies, cx))),
            );
        }

        let title = div()
            .id("title-field")
            .flex_none()
            .w(px(260.))
            .h(px(30.))
            .px_2()
            .flex()
            .items_center()
            .rounded_lg()
            .border_1()
            .border_color(gpui::transparent_black())
            .hover(|s| s.border_color(theme.border).bg(theme.bg))
            .text_size(px(15.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme.title)
            .child(self.title_field.clone());

        let breadcrumb = self.render_breadcrumb(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(TITLE_BAR_HEIGHT))
            .pr_3()
            .bg(theme.bg_secondary)
            .border_b_1()
            .border_color(theme.border)
            .text_color(theme.fg)
            // Room for the traffic lights.
            .child(drag_area().w(px(78.)).flex_none())
            .child(drag_area().flex().flex_none().items_center().pr_1().child(icon(UiIcon::Logo, 30., theme.title)))
            .child(title)
            .children(breadcrumb)
            .child(drag_area().flex_1().min_w(px(16.)))
            .child(history)
            .child(sep())
            .child(panels)
            .into_any_element()
    }

    /// The floating tool dock at the bottom of the canvas.
    fn render_dock(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let mut dock = floating(&theme).gap_1().p(px(6.));
        for (i, (tool, ui_icon, name, keys)) in TOOLS.into_iter().enumerate() {
            if i == 2 {
                dock = dock.child(div().flex_none().w(px(1.)).h(px(24.)).mx_1().bg(theme.border));
            }
            dock = dock.child(
                icon_button(SharedString::from(format!("tool-{i}")), ui_icon, &theme, self.tool == tool, 40.)
                    .tooltip(tooltip_with(name, Some(keys)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tool(tool, cx);
                        this.refocus(window, cx);
                    })),
            );
        }
        div()
            .absolute()
            .bottom(px(16.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                dock.id("dock")
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()),
            )
            .into_any_element()
    }

    /// The floating zoom control in the bottom-right corner of the canvas.
    fn render_zoom(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        floating(&theme)
            .id("zoom")
            .absolute()
            .bottom(px(16.))
            .right(px(16.))
            .gap_0p5()
            .p(px(4.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                icon_button("zoom-out", UiIcon::Minus, &theme, false, 30.)
                    .tooltip(tooltip_with("Dézoomer", Some("⌘-")))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_out(cx))),
            )
            .child(
                div()
                    .w(px(52.))
                    .h(px(26.))
                    .px_1()
                    .flex()
                    .items_center()
                    .rounded_md()
                    .hover(|s| s.bg(theme.bg))
                    .text_size(px(12.))
                    .child(self.zoom_field.clone()),
            )
            .child(
                icon_button("zoom-in", UiIcon::Plus, &theme, false, 30.)
                    .tooltip(tooltip_with("Zoomer", Some("⌘+")))
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_in(cx))),
            )
            .into_any_element()
    }
}

/// With `ALGOFORGE_FRAME_LOG` set, prints `frame <epoch seconds>` on stderr for every
/// render of the editor (benchmarks count frames from it).
fn log_frame() {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ENABLED.get_or_init(|| std::env::var_os("ALGOFORGE_FRAME_LOG").is_some()) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        eprintln!("frame {:.6}", t.as_secs_f64());
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        log_frame();
        self.sync_window_title(window, cx);
        let theme = self.theme.clone();

        let header = self.render_header(cx);
        let canvas = self.render_canvas(window, cx);
        let dock = self.render_dock(cx);
        let zoom = self.render_zoom(cx);
        let panel = match self.panel {
            Some(Panel::Library) if !self.exam => Some(self.render_library(window, cx)),
            Some(Panel::Dictionary) => Some(self.render_dictionary(window, cx)),
            Some(Panel::Anomalies) if !self.exam => Some(self.render_anomalies(window, cx)),
            _ => None,
        };
        let menu = self.render_context_menu(cx).map(|menu| {
            let position = self.context_menu.as_ref().map(|m| m.position).unwrap_or(point(px(0.), px(0.)));
            deferred(anchored().position(position).snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1)
        });
        let dialog = self.render_dialog(window, cx);

        let root = div()
            .track_focus(&self.focus_handle)
            .key_context("Editor")
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.bg)
            .text_color(theme.fg)
            .font(ui_font())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.context_menu.take().is_some() {
                        cx.notify();
                    }
                }),
            );
        self.register_actions(root, cx)
            .child(header)
            .child(
                div().flex_1().min_h_0().flex().child(
                    div().relative().flex_1().min_w_0().h_full().child(canvas).child(dock).child(zoom),
                )
                .children(panel),
            )
            .children(menu)
            .children(dialog)
    }
}
