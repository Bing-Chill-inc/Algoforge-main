//! What a plan looks like, as primitives in the editor's logical unit. The canvas
//! paints them with GPUI and the exporters turn them into SVG/PNG/JPG/PDF, so
//! exports match the screen.

use crate::geometry::*;
use crate::model::*;

/// Theme colour roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Fg,
    Bg,
    Title,
    Good,
    Error,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Loop,
    Exit,
}

/// An editable text slot of an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    Label,
    Inputs,
    Outputs,
    Condition(usize),
    Switch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f64,
    /// Shrink down to this fraction of `size` to fit (`adjustFontSize`).
    pub autofit_min: Option<f64>,
    pub align: Align,
    pub wrap: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Rect { r: Rect, fill: Option<Paint>, stroke: Option<(Paint, f64)> },
    Polygon { points: Vec<Point>, fill: Option<Paint>, stroke: Option<(Paint, f64)> },
    /// An open polyline.
    Line { points: Vec<Point>, width: f64, paint: Paint },
    Icon { r: Rect, icon: Icon, paint: Paint },
    Text { r: Rect, text: String, style: TextStyle, paint: Paint },
}

pub const LINE_WIDTH: f64 = 0.1;
const BRACE_STROKE: f64 = 0.13;
const BRACE_WIDTH: f64 = 1.5;
pub const LABEL_FONT: f64 = 1.2;
pub const AUTOFIT_MIN: f64 = 0.45 / 1.2;

pub fn text_style(slot: Slot) -> TextStyle {
    match slot {
        Slot::Label | Slot::Condition(_) => {
            TextStyle { size: LABEL_FONT, autofit_min: Some(AUTOFIT_MIN), align: Align::Center, wrap: true }
        }
        Slot::Inputs => TextStyle { size: LABEL_FONT, autofit_min: Some(AUTOFIT_MIN), align: Align::Right, wrap: true },
        Slot::Outputs => TextStyle { size: LABEL_FONT, autofit_min: Some(AUTOFIT_MIN), align: Align::Left, wrap: true },
        Slot::Switch => TextStyle { size: FONT_SIZE, autofit_min: None, align: Align::Center, wrap: false },
    }
}

/// Rectangles of an element's editable text slots (absolute, in vw).
pub fn slots(doc: &Document, id: NodeId) -> Vec<(Slot, Rect)> {
    let Some(node) = doc.node(id) else { return Vec::new() };
    let (x, y) = (node.x, node.y);
    match &node.kind {
        Kind::Problem(p) => {
            let label = if p.procedure {
                Rect { x: x + 11.2, y: y + 0.2, w: 7.6, h: 3.6 }
            } else {
                Rect { x: x + 10.3, y: y + 0.2, w: 9.4, h: 3.6 }
            };
            vec![
                (Slot::Inputs, Rect { x: x + BRACE_WIDTH, y: y + 0.2, w: 10.0 - 2.0 * BRACE_WIDTH - 0.2, h: 3.6 }),
                (Slot::Label, label),
                (Slot::Outputs, Rect { x: x + 20.0 + BRACE_WIDTH + 0.2, y: y + 0.2, w: 10.0 - 2.0 * BRACE_WIDTH - 0.2, h: 3.6 }),
            ]
        }
        Kind::Alternative(a) => {
            let n = a.conditions.len();
            let mut out = Vec::new();
            if a.is_switch() {
                out.push((Slot::Switch, Rect { x: x + 0.3, y: y + 0.1, w: CONDITION_WIDTH * n as f64 - 0.6, h: 1.8 }));
                for i in 0..n {
                    out.push((
                        Slot::Condition(i),
                        Rect { x: x + CONDITION_WIDTH * i as f64 + 0.3, y: y + 2.1, w: CONDITION_WIDTH - 0.6, h: 1.8 },
                    ));
                }
            } else {
                for i in 0..n {
                    out.push((
                        Slot::Condition(i),
                        Rect { x: x + CONDITION_WIDTH * i as f64 + 0.3, y: y + 0.2, w: CONDITION_WIDTH - 0.6, h: 3.6 },
                    ));
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

pub fn slot_text(doc: &Document, id: NodeId, slot: Slot) -> Option<String> {
    let node = doc.node(id)?;
    match (&node.kind, slot) {
        (Kind::Problem(p), Slot::Label) => Some(p.label.clone()),
        (Kind::Problem(p), Slot::Inputs) => Some(p.inputs.clone()),
        (Kind::Problem(p), Slot::Outputs) => Some(p.outputs.clone()),
        (Kind::Alternative(a), Slot::Condition(i)) => a.conditions.get(i).map(|c| c.label.clone()),
        (Kind::Alternative(a), Slot::Switch) => a.switch_expression.clone(),
        _ => None,
    }
}

/// Write a slot's text into the model; returns whether it changed.
pub fn set_slot_text(doc: &mut Document, id: NodeId, slot: Slot, text: &str) -> bool {
    let Some(node) = doc.node_mut(id) else { return false };
    let target = match (&mut node.kind, slot) {
        (Kind::Problem(p), Slot::Label) => &mut p.label,
        (Kind::Problem(p), Slot::Inputs) => &mut p.inputs,
        (Kind::Problem(p), Slot::Outputs) => &mut p.outputs,
        (Kind::Alternative(a), Slot::Condition(i)) => match a.conditions.get_mut(i) {
            Some(c) => &mut c.label,
            None => return false,
        },
        (Kind::Alternative(a), Slot::Switch) => match &mut a.switch_expression {
            Some(e) => e,
            None => return false,
        },
        _ => return false,
    };
    if target == text {
        return false;
    }
    *target = text.to_owned();
    true
}

/// The slot under a point, if any.
pub fn slot_at(doc: &Document, id: NodeId, p: Point) -> Option<Slot> {
    let node = doc.node(id)?;
    // Problems: the whole column is the hit area of données and résultats.
    if let Kind::Problem(_) = node.kind {
        let local = p.x - node.x;
        if (0.0..PROBLEM_HEIGHT).contains(&(p.y - node.y)) {
            if (0.0..10.0).contains(&local) {
                return Some(Slot::Inputs);
            }
            if (20.0..30.0).contains(&local) {
                return Some(Slot::Outputs);
            }
        }
    }
    slots(doc, id).into_iter().find(|(_, r)| r.contains(p)).map(|(s, _)| s)
}

pub struct SceneOptions<'a> {
    /// Include editable texts (exports); the canvas shows them as live fields.
    pub field_text: bool,
    /// Width of the text in each données/résultats slot, to place the braces.
    pub info_width: &'a dyn Fn(NodeId, Slot) -> f64,
}

/// Lines of a link, including the decomposition symbol.
pub fn link_shapes(prims: &[Prim]) -> Vec<Shape> {
    let mut out = Vec::new();
    for p in prims {
        match *p {
            Prim::Line(a, b) => out.push(Shape::Line { points: vec![a, b], width: LINE_WIDTH, paint: Paint::Fg }),
            Prim::DecompositionSymbol(a) => out.push(Shape::Line {
                points: vec![
                    Point::new(a.x - 0.55, a.y),
                    Point::new(a.x - 0.55, a.y + 1.5),
                    Point::new(a.x + 0.55, a.y + 1.5),
                    Point::new(a.x + 0.55, a.y),
                ],
                width: LINE_WIDTH,
                paint: Paint::Fg,
            }),
        }
    }
    out
}

/// A curly brace drawn as a thin vector stroke in the `BRACE_WIDTH`-wide column
/// `r` (`"{"` opens on the left of a text, `"}"` closes on its right).
fn brace(r: Rect, text: &str) -> Shape {
    let opening = text == "{";
    // x of the hook ends (towards the text), of the spine and of the tip.
    let (ends, spine, tip) = if opening { (r.x + 1.25, r.x + 0.85, r.x + 0.45) } else { (r.x + 0.25, r.x + 0.65, r.x + 1.05) };
    let (top, bottom) = (r.y + 0.35, r.y + r.h - 0.35);
    let mid = (top + bottom) / 2.0;
    let hook = 0.45;
    let mut points = vec![Point::new(ends, top)];
    let mut quad = |ctrl: Point, to: Point| {
        let from = *points.last().unwrap();
        for i in 1..=8 {
            let t = f64::from(i) / 8.0;
            let u = 1.0 - t;
            points.push(Point::new(
                u * u * from.x + 2.0 * u * t * ctrl.x + t * t * to.x,
                u * u * from.y + 2.0 * u * t * ctrl.y + t * t * to.y,
            ));
        }
    };
    quad(Point::new(spine, top), Point::new(spine, top + hook));
    quad(Point::new(spine, mid - hook / 2.0), Point::new(spine, mid - hook));
    quad(Point::new(spine, mid), Point::new(tip, mid));
    quad(Point::new(spine, mid), Point::new(spine, mid + hook));
    quad(Point::new(spine, mid + hook / 2.0), Point::new(spine, bottom - hook));
    quad(Point::new(spine, bottom), Point::new(ends, bottom));
    Shape::Line { points, width: BRACE_STROKE, paint: Paint::Fg }
}

/// Shapes of one element.
pub fn element_shapes(doc: &Document, id: NodeId, m: &dyn Measure, opts: &SceneOptions) -> Vec<Shape> {
    let Some(node) = doc.node(id) else { return Vec::new() };
    let (x, y) = (node.x, node.y);
    let stroke = Some((Paint::Fg, LINE_WIDTH));
    let mut out = Vec::new();
    match &node.kind {
        Kind::Problem(p) => {
            if p.procedure {
                out.push(Shape::Rect { r: Rect { x: x + 10.2, y, w: 9.6, h: 4.0 }, fill: Some(Paint::Bg), stroke });
                out.push(Shape::Rect { r: Rect { x: x + 11.0, y, w: 8.0, h: 4.0 }, fill: Some(Paint::Bg), stroke });
            } else {
                out.push(Shape::Rect { r: Rect { x: x + 10.0, y, w: 10.0, h: 4.0 }, fill: Some(Paint::Bg), stroke });
            }
            for (slot, text) in [(Slot::Inputs, &p.inputs), (Slot::Outputs, &p.outputs)] {
                if text.is_empty() {
                    continue;
                }
                let r = slots(doc, id).into_iter().find(|(s, _)| *s == slot).map(|(_, r)| r).unwrap();
                let w = (opts.info_width)(id, slot).clamp(0.3, r.w);
                let (left, right) = match slot {
                    Slot::Inputs => (r.right() - w - BRACE_WIDTH, r.right()),
                    _ => (r.x - BRACE_WIDTH, r.x + w),
                };
                out.push(brace(Rect { x: left, y, w: BRACE_WIDTH, h: 4.0 }, "{"));
                out.push(brace(Rect { x: right, y, w: BRACE_WIDTH, h: 4.0 }, "}"));
            }
        }
        Kind::Alternative(a) => {
            let n = a.conditions.len() as f64;
            let right = x + CONDITION_WIDTH * n;
            out.push(Shape::Rect { r: Rect { x, y, w: right - x, h: 4.0 }, fill: Some(Paint::Bg), stroke: None });
            for (edge, dir) in [(x, -1.0), (right, 1.0)] {
                out.push(Shape::Polygon {
                    points: vec![
                        Point::new(edge, y),
                        Point::new(edge + dir * TRIANGLE_OVERHANG, y + 2.0),
                        Point::new(edge, y + 4.0),
                    ],
                    fill: Some(Paint::Bg),
                    stroke: None,
                });
                out.push(Shape::Line {
                    points: vec![
                        Point::new(edge, y),
                        Point::new(edge + dir * TRIANGLE_OVERHANG, y + 2.0),
                        Point::new(edge, y + 4.0),
                    ],
                    width: LINE_WIDTH,
                    paint: Paint::Fg,
                });
            }
            for yy in [y, y + 4.0] {
                out.push(Shape::Line { points: vec![Point::new(x, yy), Point::new(right, yy)], width: LINE_WIDTH, paint: Paint::Fg });
            }
            let top = if a.is_switch() { y + 2.0 } else { y };
            for i in 1..a.conditions.len() {
                let xx = x + CONDITION_WIDTH * i as f64;
                out.push(Shape::Line { points: vec![Point::new(xx, top), Point::new(xx, y + 4.0)], width: LINE_WIDTH / 2.0, paint: Paint::Fg });
            }
            if a.is_switch() {
                out.push(Shape::Line {
                    points: vec![Point::new(x - TRIANGLE_OVERHANG, y + 2.0), Point::new(right + TRIANGLE_OVERHANG, y + 2.0)],
                    width: LINE_WIDTH / 2.0,
                    paint: Paint::Fg,
                });
            }
        }
        Kind::Loop(l) => {
            out.push(Shape::Icon { r: Rect { x, y, w: ICON_SIZE, h: ICON_SIZE }, icon: Icon::Loop, paint: Paint::Fg });
            if let Some(b) = &l.bounds {
                let lines = b.summary_lines();
                let line_h = LOOP_TEXT_SIZE * 1.2;
                let top = y + (ICON_SIZE - line_h * lines.len() as f64) / 2.0;
                let w = loop_text_width(b, m);
                for (i, line) in lines.into_iter().enumerate() {
                    out.push(Shape::Text {
                        r: Rect { x: x + ICON_SIZE + LOOP_TEXT_GAP, y: top + line_h * i as f64, w: w + 0.5, h: line_h },
                        text: line,
                        style: TextStyle { size: LOOP_TEXT_SIZE, autofit_min: None, align: Align::Left, wrap: false },
                        paint: Paint::Fg,
                    });
                }
            }
        }
        Kind::Exit => {
            out.push(Shape::Icon { r: Rect { x, y, w: ICON_SIZE, h: ICON_SIZE }, icon: Icon::Exit, paint: Paint::Fg })
        }
    }
    if opts.field_text {
        for (slot, r) in slots(doc, id) {
            if let Some(text) = slot_text(doc, id, slot)
                && !text.trim().is_empty()
            {
                out.push(Shape::Text { r, text, style: text_style(slot), paint: Paint::Fg });
            }
        }
    }
    out
}

/// Everything painted in a plan: links first, then elements in z-order.
pub fn plan_shapes(doc: &Document, plan: PlanId, m: &dyn Measure, opts: &SceneOptions) -> Vec<Shape> {
    plan_shapes_filtered(doc, plan, m, opts, None)
}

/// Like [`plan_shapes`], limited to `only` (and the links between them).
pub fn plan_shapes_filtered(
    doc: &Document,
    plan: PlanId,
    m: &dyn Measure,
    opts: &SceneOptions,
    only: Option<&std::collections::HashSet<NodeId>>,
) -> Vec<Shape> {
    let keep = |id: &NodeId| only.is_none_or(|o| o.contains(id));
    let mut out = Vec::new();
    for (slot, child, prims) in plan_links(doc, plan, m) {
        if keep(&slot.node) && keep(&child) {
            out.extend(link_shapes(&prims));
        }
    }
    for id in doc.plan_elements(plan) {
        if keep(&id) {
            out.extend(element_shapes(doc, id, m, opts));
        }
    }
    out
}

/// Like [`plan_shapes`], limited to what can show inside `view` (viewport
/// culling): elements whose painted area meets it, and links whose ends'
/// bounding box does.
pub fn plan_shapes_in(doc: &Document, plan: PlanId, m: &dyn Measure, opts: &SceneOptions, view: Rect) -> Vec<Shape> {
    let near = |id: NodeId| element_extent(doc, id, m).intersects(&view);
    let mut out = Vec::new();
    for id in doc.plan_elements(plan) {
        for slot in doc.parent_slots(id) {
            for &child in doc.children_of(slot) {
                // A link stays inside the box of its two ends.
                if element_extent(doc, id, m).union(&element_extent(doc, child, m)).intersects(&view) {
                    out.extend(link_shapes(&link_prims(doc, slot, child, m)));
                }
            }
        }
    }
    for id in doc.plan_elements(plan) {
        if near(id) {
            out.extend(element_shapes(doc, id, m, opts));
        }
    }
    out
}

/// Area an element may paint into, with room for overflowing text.
pub fn element_extent(doc: &Document, id: NodeId, m: &dyn Measure) -> Rect {
    const SLACK: f64 = 2.0;
    let r = visual_bounds(doc, id, m);
    Rect { x: r.x - SLACK, y: r.y - SLACK, w: r.w + 2.0 * SLACK, h: r.h + 2.0 * SLACK }
}

/// Bounds of a list of shapes.
pub fn shapes_bounds(shapes: &[Shape]) -> Option<Rect> {
    let mut acc: Option<Rect> = None;
    let mut add = |r: Rect| acc = Some(acc.map_or(r, |a: Rect| a.union(&r)));
    for s in shapes {
        match s {
            Shape::Rect { r, .. } | Shape::Icon { r, .. } | Shape::Text { r, .. } => add(*r),
            Shape::Polygon { points, .. } | Shape::Line { points, .. } => {
                for w in points.windows(2) {
                    add(Rect::from_points(w[0], w[1]));
                }
            }
        }
    }
    acc
}

/// The topmost element under `p` (alternatives include their diamonds).
pub fn element_at(doc: &Document, plan: PlanId, p: Point, m: &dyn Measure) -> Option<NodeId> {
    doc.plan_elements(plan).into_iter().rev().find(|id| {
        let r = visual_bounds(doc, *id, m);
        if !r.contains(p) {
            return false;
        }
        // Diamonds: only inside the triangle.
        if let Some(Kind::Alternative(_)) = doc.node(*id).map(|n| &n.kind) {
            let b = bounds(doc, *id, m);
            let dy = (p.y - (b.y + 2.0)).abs();
            if p.x < b.x {
                return b.x - p.x <= 2.0 - dy;
            }
            if p.x > b.right() {
                return p.x - b.right() <= 2.0 - dy;
            }
        }
        true
    })
}

/// Which branch of an alternative is under `p`.
pub fn branch_at(doc: &Document, id: NodeId, p: Point) -> Option<usize> {
    let node = doc.node(id)?;
    let Kind::Alternative(a) = &node.kind else { return None };
    let local = p.x - node.x;
    if local < 0.0 {
        return None;
    }
    let i = (local / CONDITION_WIDTH) as usize;
    (i < a.conditions.len()).then_some(i)
}
