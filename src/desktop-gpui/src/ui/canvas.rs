//! The plan canvas: shapes painted with GPUI, live text fields and the hover
//! controls of alternatives and problems placed over them.

use std::collections::HashMap;

use gpui::{
    AnyElement, Bounds, Context, Corners, Edges, Hsla, MouseButton, PathBuilder, Pixels, SharedString, TextAlign,
    TextRun, Window, canvas, div, point, prelude::*, px, quad, size, BorderStyle,
};

use crate::assets::UiIcon;
use crate::geometry::{self, Measure, Point as VPoint, Rect};
use crate::ui::widgets::icon;
use crate::model::*;
use crate::scene::{self, Paint, Shape, Slot};
use crate::theme::Theme;
use crate::ui::editor::{Editor, FieldKey, Tool, ui_font};

pub fn color(theme: &Theme, p: Paint) -> Hsla {
    match p {
        Paint::Fg => theme.fg,
        Paint::Bg => theme.bg,
        Paint::Title => theme.title,
        Paint::Good => theme.good,
        Paint::Error => theme.error,
        Paint::Warning => theme.warning,
    }
}

/// An outline drawn around an element (selection, hover, anomalies...).
pub struct Highlight {
    pub r: Rect,
    pub color: Hsla,
    pub width: f32,
    pub fill: Option<Hsla>,
}

/// Everything the paint closure needs, computed during render.
struct CanvasData {
    shapes: Vec<Shape>,
    highlights: Vec<Highlight>,
    grid: bool,
    rubber: Option<Rect>,
    unit: f32,
    scroll: VPoint,
    theme: Theme,
}

/// Paint scene shapes (and selection highlights / rubber band) into `bounds`.
#[allow(clippy::too_many_arguments)]
pub fn paint_scene(
    bounds: Bounds<Pixels>,
    shapes: &[Shape],
    highlights: &[Highlight],
    grid: bool,
    rubber: Option<Rect>,
    u: f32,
    s: VPoint,
    theme: &Theme,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let to = |p: VPoint| point(bounds.origin.x + px(((p.x - s.x) as f32) * u), bounds.origin.y + px(((p.y - s.y) as f32) * u));
    let rect = |r: Rect| Bounds::new(to(VPoint::new(r.x, r.y)), size(px(r.w as f32 * u), px(r.h as f32 * u)));
    window.paint_quad(gpui::fill(bounds, theme.bg));
    if grid {
        paint_dot_grid(bounds, u, s, theme, window);
    }
    // Behind the shapes: outlines read as halos around the elements.
    for h in highlights {
        let b = rect(h.r);
        let radius = px((0.35 * u).clamp(3., 10.));
        window.paint_quad(quad(
            b,
            Corners::all(radius),
            h.fill.unwrap_or(gpui::transparent_black()),
            Edges::all(px(h.width)),
            h.color,
            BorderStyle::Solid,
        ));
    }
    for shape in shapes {
        match shape {
            Shape::Rect { r, fill, stroke } => {
                let (bw, bc) = stroke.map_or((0.0, theme.fg), |(p, w)| ((w as f32 * u).max(1.0), color(theme, p)));
                window.paint_quad(quad(
                    rect(*r),
                    Corners::default(),
                    fill.map_or(gpui::transparent_black(), |f| color(theme, f)),
                    Edges::all(px(bw)),
                    bc,
                    BorderStyle::Solid,
                ));
            }
            Shape::Polygon { points, fill, stroke } => {
                if let Some(f) = fill {
                    let mut b = PathBuilder::fill();
                    b.move_to(to(points[0]));
                    for p in &points[1..] {
                        b.line_to(to(*p));
                    }
                    b.close();
                    if let Ok(path) = b.build() {
                        window.paint_path(path, color(theme, *f));
                    }
                }
                if let Some((p, w)) = stroke {
                    let mut b = PathBuilder::stroke(px((*w as f32 * u).max(1.0)));
                    b.move_to(to(points[0]));
                    for q in &points[1..] {
                        b.line_to(to(*q));
                    }
                    b.close();
                    if let Ok(path) = b.build() {
                        window.paint_path(path, color(theme, *p));
                    }
                }
            }
            Shape::Line { points, width, paint } => {
                let w = (*width as f32 * u).max(1.0);
                let c = color(theme, *paint);
                let axis_aligned = points.windows(2).all(|s| s[0].x == s[1].x || s[0].y == s[1].y);
                if !axis_aligned && points.len() > 2 {
                    // Curves (braces): one stroked path, so joints stay smooth.
                    let mut pb = PathBuilder::stroke(px(w));
                    pb.move_to(to(points[0]));
                    for p in &points[1..] {
                        pb.line_to(to(*p));
                    }
                    if let Ok(path) = pb.build() {
                        window.paint_path(path, c);
                    }
                    continue;
                }
                for seg in points.windows(2) {
                    let (a, b) = (to(seg[0]), to(seg[1]));
                    if a.x == b.x || a.y == b.y {
                        // Axis-aligned: crisp quads.
                        let x0 = a.x.min(b.x) - px(if a.x == b.x { w / 2. } else { 0. });
                        let y0 = a.y.min(b.y) - px(if a.y == b.y { w / 2. } else { 0. });
                        let ww = if a.x == b.x { px(w) } else { (a.x - b.x).abs() + px(w / 2.) };
                        let hh = if a.y == b.y { px(w) } else { (a.y - b.y).abs() + px(w / 2.) };
                        window.paint_quad(gpui::fill(Bounds::new(point(x0, y0), size(ww, hh)), c));
                    } else {
                        let mut pb = PathBuilder::stroke(px(w));
                        pb.move_to(a);
                        pb.line_to(b);
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, c);
                        }
                    }
                }
            }
            Shape::Icon { r, icon, paint } => {
                let _ = window.paint_svg(
                    rect(*r),
                    SharedString::from(format!("icon-{icon:?}")),
                    Some(crate::icons::mask(*icon)),
                    gpui::TransformationMatrix::unit(),
                    color(theme, *paint),
                    cx,
                );
            }
            Shape::Text { r, text, style, paint } => {
                let (size_vw, lines) = {
                    let m = crate::ui::editor::WindowMeasure { window, font: ui_font() };
                    crate::export::fit_text(text, *r, style, &m)
                };
                let font_size = px(size_vw as f32 * u);
                let lh = font_size * 1.2;
                let b = rect(*r);
                let total = lh * lines.len() as f32;
                let mut y = b.origin.y + (b.size.height - total) / 2.;
                let align = match style.align {
                    scene::Align::Left => TextAlign::Left,
                    scene::Align::Center => TextAlign::Center,
                    scene::Align::Right => TextAlign::Right,
                };
                for line_text in lines {
                    let run = TextRun {
                        len: line_text.len(),
                        font: ui_font(),
                        color: color(theme, *paint),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(line_text.into(), font_size, &[run], None);
                    let _ = line.paint(point(b.origin.x, y), lh, align, Some(b.size.width), window, cx);
                    y += lh;
                }
            }
        }
    }
    if let Some(r) = rubber {
        let b = rect(r);
        window.paint_quad(quad(
            b,
            Corners::default(),
            theme.title.opacity(0.08),
            Edges::all(px(1.)),
            theme.title,
            BorderStyle::Dashed,
        ));
    }
}

/// The outline of an element's drawn shape (box, condition row, icon), where
/// hover, selection and anomaly halos go.
fn halo_rect(doc: &Document, id: NodeId, m: &dyn Measure) -> Rect {
    let b = geometry::visual_bounds(doc, id, m);
    match doc.node(id).map(|n| (n, &n.kind)) {
        Some((n, Kind::Problem(_))) => Rect { x: n.x + 10.0, y: n.y, w: 10.0, h: 4.0 },
        _ => Rect { h: b.h.min(4.0), ..b },
    }
}

/// A light dot grid anchored to the plan, thinned out when zoomed out.
fn paint_dot_grid(bounds: Bounds<Pixels>, u: f32, s: VPoint, theme: &Theme, window: &mut Window) {
    let mut step = 2.0 * u;
    while step < 14.0 {
        step *= 2.0;
    }
    let dot = (u / 10.0).clamp(1.0, 2.0);
    let color = theme.border.opacity(0.8);
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let start_x = -((s.x as f32 * u).rem_euclid(step));
    let start_y = -((s.y as f32 * u).rem_euclid(step));
    let mut y = start_y;
    while y < h {
        let mut x = start_x;
        while x < w {
            let p = point(bounds.origin.x + px(x - dot / 2.), bounds.origin.y + px(y - dot / 2.));
            window.paint_quad(quad(Bounds::new(p, size(px(dot), px(dot))), Corners::all(px(dot / 2.)), color, Edges::default(), color, BorderStyle::Solid));
            x += step;
        }
        y += step;
    }
}

fn paint_shapes(bounds: Bounds<Pixels>, data: CanvasData, window: &mut Window, cx: &mut gpui::App) {
    paint_scene(bounds, &data.shapes, &data.highlights, data.grid, data.rubber, data.unit, data.scroll, &data.theme, window, cx);
}

impl Editor {
    pub fn render_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let u = self.unit();
        let scroll = self.scroll();
        let plan = self.plan;

        // Viewport culling: only what can show in the canvas is laid out and
        // painted. The window size bounds the canvas size without lagging a
        // frame behind like the measured canvas bounds would.
        let view = {
            let size = window.viewport_size();
            Rect { x: scroll.x, y: scroll.y, w: f64::from(f32::from(size.width) / u), h: f64::from(f32::from(size.height) / u) }
        };
        let visible: Vec<NodeId> = {
            let m = self.measure(window);
            let editing = self.editing_field().map(|k| k.node);
            self.doc
                .plan_elements(plan)
                .into_iter()
                // The field being edited stays rendered so it keeps the focus.
                .filter(|&id| Some(id) == editing || scene::element_extent(&self.doc, id, &m).intersects(&view))
                .collect()
        };

        // Widths of données/résultats text, for brace placement.
        let mut info_widths: HashMap<(NodeId, Slot), f64> = HashMap::new();
        for ((key, (field, _)), _) in self.fields.iter().zip(0..) {
            if let Some(w) = field.read(cx).content_width() {
                info_widths.insert((key.node, key.slot), f64::from(f32::from(w)) / u as f64);
            }
        }
        let shapes = {
            let m = self.measure(window);
            let info = |id: NodeId, slot: Slot| -> f64 {
                info_widths.get(&(id, slot)).copied().unwrap_or_else(|| {
                    let text = scene::slot_text(&self.doc, id, slot).unwrap_or_default();
                    m.text_width(&text, scene::LABEL_FONT)
                })
            };
            let opts = scene::SceneOptions { field_text: false, info_width: &info };
            scene::plan_shapes_in(&self.doc, plan, &m, &opts, view)
        };

        let mut highlights = Vec::new();
        {
            let m = self.measure(window);
            let grow = |r: Rect, d: f64| Rect { x: r.x - d, y: r.y - d, w: r.w + 2.0 * d, h: r.h + 2.0 * d };
            let in_plan = |id: NodeId| {
                self.doc.node(id).is_some_and(|n| n.plan == plan) && scene::element_extent(&self.doc, id, &m).intersects(&view)
            };
            for (id, sev) in self.anomaly_marks() {
                if in_plan(id) {
                    let c = if sev { theme.error } else { theme.warning };
                    highlights.push(Highlight {
                        r: grow(halo_rect(&self.doc, id, &m), 0.6),
                        color: c.opacity(0.7),
                        width: 1.5,
                        fill: Some(c.opacity(0.05)),
                    });
                }
            }
            if let Some(id) = self.hovered
                && !self.is_selected(id)
                && in_plan(id)
                && !matches!(self.tool, Tool::Create(_))
            {
                highlights.push(Highlight {
                    r: grow(halo_rect(&self.doc, id, &m), 0.3),
                    color: theme.title.opacity(0.35),
                    width: 1.0,
                    fill: Some(theme.title.opacity(0.04)),
                });
            }
            for id in &self.selection {
                if in_plan(*id) {
                    highlights.push(Highlight {
                        r: grow(halo_rect(&self.doc, *id, &m), 0.3),
                        color: theme.title,
                        width: 1.5,
                        fill: Some(theme.title.opacity(0.08)),
                    });
                }
            }
            if let Some(src) = self.link_source {
                let r = match (self.doc.node(src.node).map(|n| &n.kind), src.branch) {
                    (Some(Kind::Alternative(a)), b) if b < a.conditions.len() => {
                        let n = self.doc.node(src.node).unwrap();
                        Rect { x: n.x + 10.0 * b as f64, y: n.y, w: 10.0, h: 4.0 }
                    }
                    _ => halo_rect(&self.doc, src.node, &m),
                };
                highlights.push(Highlight { r: grow(r, 0.3), color: theme.good, width: 2.5, fill: Some(theme.good.opacity(0.12)) });
            }
            if let Some((id, t)) = self.flash
                && t.elapsed().as_millis() < 1600
                && in_plan(id)
            {
                highlights.push(Highlight {
                    r: grow(halo_rect(&self.doc, id, &m), 0.9),
                    color: theme.title,
                    width: 4.0,
                    fill: None,
                });
            }
        }

        let data = CanvasData { shapes, highlights, grid: true, rubber: self.rubber_band(), unit: u, scroll, theme: theme.clone() };
        let bounds_cell = self.canvas_bounds.clone();
        let painter = canvas(
            move |bounds, _, _| {
                bounds_cell.set(bounds);
            },
            move |bounds, (), window, cx| paint_shapes(bounds, data, window, cx),
        )
        .absolute()
        .size_full();

        let to_px = |p: VPoint| ((p.x - scroll.x) as f32 * u, (p.y - scroll.y) as f32 * u);
        let mut overlays: Vec<AnyElement> = Vec::new();
        let elements = visible;

        // Hover controls (under the text fields).
        for &id in &elements {
            let Some(node) = self.doc.node(id) else { continue };
            match &node.kind {
                Kind::Alternative(a) => {
                    let n = a.conditions.len();
                    let (x, y) = to_px(VPoint::new(node.x, node.y));
                    let fg = theme.fg_forward;
                    for (side, label) in [(-1.0f32, "-"), (1.0, "+")] {
                        let left = if side < 0.0 { x - 2.0 * u } else { x + 10.0 * n as f32 * u };
                        overlays.push(
                            div()
                                .id(SharedString::from(format!("tri-{id}-{label}")))
                                .absolute()
                                .left(px(left))
                                .top(px(y))
                                .w(px(2.0 * u))
                                .h(px(4.0 * u))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(1.8 * u))
                                .text_color(gpui::transparent_black())
                                .hover(move |s| s.text_color(fg))
                                .cursor_pointer()
                                .child(label)
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.end_editing(window, cx);
                                        if side < 0.0 {
                                            this.remove_condition(id, None, cx);
                                        } else {
                                            this.add_condition(id, None, cx);
                                        }
                                    }),
                                )
                                .into_any_element(),
                        );
                    }
                    let row_top = if a.is_switch() { 2.0 } else { 0.0 };
                    for i in 0..n {
                        overlays.push(self.condition_controls(id, i, n, x + 10.0 * i as f32 * u, y + row_top * u, 4.0 - row_top, cx));
                    }
                }
                Kind::Problem(p) if p.subplan.is_some() => {
                    let (x, y) = to_px(VPoint::new(node.x + 18.75, node.y + 2.75));
                    overlays.push(
                        div()
                            .id(SharedString::from(format!("open-{id}")))
                            .absolute()
                            .left(px(x))
                            .top(px(y))
                            .size(px((0.9 * u).max(12.)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(0.25 * u))
                            .border_1()
                            .border_color(theme.fg)
                            .bg(theme.fg_semi_transparent)
                            .text_size(px((0.75 * u).max(9.)))
                            .text_color(theme.fg)
                            .cursor_pointer()
                            .child("+")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.end_editing(window, cx);
                                    this.open_subplan(id, cx);
                                }),
                            )
                            .into_any_element(),
                    );
                }
                _ => {}
            }
        }

        // Live text fields.
        for &id in &elements {
            for (slot, r) in scene::slots(&self.doc, id) {
                let key = FieldKey { node: id, slot };
                let field = self.field(key, window, cx);
                let style = scene::text_style(slot);
                let (x, y) = to_px(VPoint::new(r.x, r.y));
                overlays.push(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(r.w as f32 * u))
                        .h(px(r.h as f32 * u))
                        .text_size(px(style.size as f32 * u))
                        .text_color(theme.fg)
                        .child(field)
                        .into_any_element(),
                );
            }
        }

        let cursor = match self.tool {
            Tool::Pointer => gpui::CursorStyle::Arrow,
            Tool::Link => gpui::CursorStyle::PointingHand,
            Tool::Create(_) => gpui::CursorStyle::Crosshair,
        };

        div()
            .id("canvas")
            .relative()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.set_hovered(None, cx);
                }
            }))
            .on_drop(cx.listener(Self::on_drop_library))
            .on_drop(cx.listener(Self::on_drop_files))
            .child(painter)
            .children(overlays)
            .into_any_element()
    }

    /// The hover controls of one condition: delete, insert left/right, move.
    #[allow(clippy::too_many_arguments)]
    fn condition_controls(&self, alt: NodeId, i: usize, n: usize, x: f32, y: f32, h: f32, cx: &mut Context<Self>) -> AnyElement {
        let u = self.unit();
        let theme = &self.theme;
        let group = SharedString::from(format!("cond-{alt}-{i}"));
        let btn = |id: &str| {
            div()
                .id(SharedString::from(format!("{group}-{id}")))
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .opacity(0.)
                .group_hover(group.clone(), |s| s.opacity(0.9))
                .hover(|s| s.opacity(1.))
        };
        let font = px((1.0 * u).max(9.));
        let mut root = div().id(group.clone()).group(group.clone()).absolute().left(px(x)).top(px(y)).w(px(10.0 * u)).h(px((h + 2.5) * u));
        if n > 1 {
            root = root.child(
                btn("del")
                    .left(px(4.0 * u))
                    .top(px(0.))
                    .w(px(2.0 * u))
                    .h(px(1.0 * u))
                    .rounded_b(px(0.5 * u))
                    .bg(theme.error)
                    .child(icon(UiIcon::Minus, 0.8 * u, theme.bg))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.end_editing(window, cx);
                            this.remove_condition(alt, Some(i), cx);
                        }),
                    ),
            );
        }
        let plus = |id: &str, left: bool, cx: &mut Context<Self>| {
            btn(id)
                .when(left, |d| d.left(px(0.2 * u)))
                .when(!left, |d| d.right(px(0.2 * u)))
                .top(px((h - 1.3) / 2.0 * u))
                .size(px(1.3 * u))
                .rounded_full()
                .bg(theme.good)
                .shadow_sm()
                .child(icon(UiIcon::Plus, 0.9 * u, theme.bg))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.end_editing(window, cx);
                        this.add_condition(alt, Some(if left { i } else { i + 1 }), cx);
                    }),
                )
        };
        root = root.child(plus("addl", true, cx)).child(plus("addr", false, cx));
        let arrow = |id: &str, dir: isize, label: &'static str, cx: &mut Context<Self>| {
            div()
                .id(SharedString::from(format!("{group}-{id}")))
                .px(px(0.4 * u))
                .cursor_pointer()
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.end_editing(window, cx);
                        this.shift_condition(alt, i, dir, cx);
                    }),
                )
        };
        root = root.child(
            div()
                .absolute()
                .left(px(2.0 * u))
                .top(px((h + 0.5) * u))
                .w(px(6.0 * u))
                .h(px(1.5 * u))
                .flex()
                .justify_center()
                .items_center()
                .text_size(font)
                .text_color(theme.fg_forward)
                .opacity(0.)
                .group_hover(group.clone(), |s| s.opacity(0.9))
                .when(i > 0, |d| d.child(arrow("left", -1, "←", cx)))
                .when(i + 1 < n, |d| d.child(arrow("right", 1, "→", cx))),
        );
        root.into_any_element()
    }
}
