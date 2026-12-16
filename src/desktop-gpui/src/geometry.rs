//! Element geometry, anchors and link drawing, in the editor's logical unit ("vw").
//!
//! Sizes come from the web editor's stylesheet (elements are fixed-size and their
//! text shrinks to fit), anchors from the `getAncre*` methods and link shapes from
//! `LienCompositionProbleme`, `LienTriple` and `LienDroit`.

use crate::model::*;

pub const FONT_SIZE: f64 = 0.75;
pub const LOOP_TEXT_SIZE: f64 = 1.0;
pub const PROBLEM_WIDTH: f64 = 30.0;
pub const PROBLEM_HEIGHT: f64 = 4.0;
/// `Probleme.getTailleOrdonnee`, used for anchors.
pub const PROBLEM_LOGICAL_HEIGHT: f64 = 4.75;
pub const COLUMN_WIDTH: f64 = 10.0;
pub const PROCEDURE_NAME_WIDTH: f64 = 8.0;
pub const CONDITION_WIDTH: f64 = 10.0;
pub const STRUCTURE_HEIGHT: f64 = 4.0;
pub const ICON_SIZE: f64 = 4.0;
pub const LOOP_TEXT_GAP: f64 = 0.5;
/// Half-width of the diamonds on each side of an alternative.
pub const TRIANGLE_OVERHANG: f64 = 2.0;
pub const STROKE: f64 = 0.1;

/// Text measurement in vw for a given font size in vw.
pub trait Measure {
    fn text_width(&self, text: &str, font_size: f64) -> f64;
}

/// Rough measurement used where no font system is available.
pub struct ApproxMeasure;

impl Measure for ApproxMeasure {
    fn text_width(&self, text: &str, font_size: f64) -> f64 {
        text.chars().count() as f64 * font_size * 0.55
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x <= self.right() && p.y >= self.y && p.y <= self.bottom()
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    pub fn from_points(a: Point, b: Point) -> Rect {
        Rect { x: a.x.min(b.x), y: a.y.min(b.y), w: (a.x - b.x).abs(), h: (a.y - b.y).abs() }
    }
}

/// Width of a bounded loop's text block.
pub fn loop_text_width(bounds: &LoopBounds, m: &dyn Measure) -> f64 {
    bounds
        .summary_lines()
        .iter()
        .map(|l| m.text_width(l, LOOP_TEXT_SIZE))
        .fold(0.0, f64::max)
}

/// Box size of an element (`getBoundingClientRect` of its host element).
pub fn size(kind: &Kind, m: &dyn Measure) -> (f64, f64) {
    match kind {
        Kind::Problem(_) => (PROBLEM_WIDTH, PROBLEM_HEIGHT),
        Kind::Alternative(a) => (CONDITION_WIDTH * a.conditions.len() as f64, STRUCTURE_HEIGHT),
        Kind::Loop(Loop { bounds: Some(b), .. }) => (ICON_SIZE + LOOP_TEXT_GAP + loop_text_width(b, m), ICON_SIZE),
        Kind::Loop(_) | Kind::Exit => (ICON_SIZE, ICON_SIZE),
    }
}

pub fn bounds(doc: &Document, id: NodeId, m: &dyn Measure) -> Rect {
    let Some(node) = doc.node(id) else { return Rect::default() };
    let (w, h) = size(&node.kind, m);
    Rect { x: node.x, y: node.y, w, h }
}

/// Area painted by an element, including the diamonds of alternatives.
pub fn visual_bounds(doc: &Document, id: NodeId, m: &dyn Measure) -> Rect {
    let mut r = bounds(doc, id, m);
    if matches!(doc.node(id).map(|n| &n.kind), Some(Kind::Alternative(_))) {
        r.x -= TRIANGLE_OVERHANG;
        r.w += 2.0 * TRIANGLE_OVERHANG;
    }
    r
}

/// The selection outline of an element (`RepresentationSelectionSimple.update`).
pub fn selection_rect(doc: &Document, id: NodeId, m: &dyn Measure) -> Rect {
    let r = bounds(doc, id, m);
    let node = doc.node(id);
    let height = match node.map(|n| &n.kind) {
        Some(Kind::Problem(_)) => PROBLEM_LOGICAL_HEIGHT,
        _ => r.h,
    };
    let content = match node.map(|n| &n.kind) {
        Some(Kind::Problem(_)) => Rect { x: r.x + 10.0, y: r.y, w: r.w - 20.0, h: height - 1.0 },
        Some(Kind::Alternative(_)) => Rect { x: r.x - 2.5, y: r.y, w: r.w + 6.0, h: r.h + 2.0 },
        Some(Kind::Loop(_) | Kind::Exit) => Rect { h: 4.0, ..r },
        None => r,
    };
    // `selection-simple` CSS: 0.75 padding on each side, translated by (-0.5, -0.5).
    Rect { x: content.x - 0.5, y: content.y - 0.5, w: content.w + 1.5, h: content.h + 1.5 }
}

/// `getAncreComposition`: where links from a parent arrive.
pub fn composition_anchor(doc: &Document, id: NodeId, m: &dyn Measure) -> Point {
    let Some(node) = doc.node(id) else { return Point::default() };
    match &node.kind {
        Kind::Loop(_) | Kind::Exit => Point::new(node.x + 2.0, node.y),
        kind => Point::new(node.x + size(kind, m).0 / 2.0, node.y),
    }
}

/// `getAncreDecomposition`: where links to children leave.
pub fn decomposition_anchor(doc: &Document, parent: ParentRef, m: &dyn Measure) -> Point {
    let Some(node) = doc.node(parent.node) else { return Point::default() };
    match &node.kind {
        Kind::Problem(_) => Point::new(node.x + PROBLEM_WIDTH / 2.0, node.y + PROBLEM_LOGICAL_HEIGHT - 0.7),
        Kind::Alternative(_) => Point::new(
            node.x + CONDITION_WIDTH * parent.branch as f64 + CONDITION_WIDTH / 2.0,
            node.y + 5.0 - 0.7,
        ),
        Kind::Loop(_) => Point::new(node.x + 2.0, node.y + 4.0),
        kind => {
            let (w, h) = size(kind, m);
            Point::new(node.x + w / 2.0, node.y + h - 0.7)
        }
    }
}

/// A drawing primitive of a link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prim {
    Line(Point, Point),
    /// The decomposition symbol: a "U" hanging from the anchor, 1.5 tall.
    DecompositionSymbol(Point),
}

fn steep_and_close(a: Point, b: Point) -> bool {
    let distance = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    let angle = (b.y - a.y).atan2(b.x - a.x);
    distance <= 15.0 && angle > std::f64::consts::FRAC_PI_4 && angle < 3.0 * std::f64::consts::FRAC_PI_4
}

/// The primitives drawing the link from `parent` to `child`.
pub fn link_prims(doc: &Document, parent: ParentRef, child: NodeId, m: &dyn Measure) -> Vec<Prim> {
    let a = decomposition_anchor(doc, parent, m);
    let b = composition_anchor(doc, child, m);
    let siblings = doc.children_of(parent).len();
    let kind = doc.node(parent.node).map(|n| &n.kind);
    let elbow = |drop: f64| {
        vec![
            Prim::Line(Point::new(a.x, a.y + drop), Point::new(b.x, a.y + drop)),
            Prim::Line(Point::new(b.x, a.y + drop), b),
        ]
    };
    match kind {
        Some(Kind::Problem(_)) => {
            if siblings > 1 || !steep_and_close(a, b) {
                let mut out = vec![Prim::DecompositionSymbol(a)];
                out.extend(elbow(1.5));
                out
            } else {
                vec![
                    Prim::Line(Point::new(a.x - 0.5, a.y), Point::new(b.x - 0.5, b.y)),
                    Prim::Line(Point::new(a.x + 0.5, a.y), Point::new(b.x + 0.5, b.y)),
                ]
            }
        }
        Some(Kind::Alternative(_)) if siblings <= 1 => vec![Prim::Line(a, b)],
        Some(Kind::Alternative(_) | Kind::Loop(_)) => {
            if siblings > 1 || !steep_and_close(a, b) {
                let mut out = vec![Prim::Line(a, Point::new(a.x, a.y + 0.6))];
                out.extend(elbow(0.6));
                out
            } else {
                vec![Prim::Line(a, b)]
            }
        }
        _ => Vec::new(),
    }
}

/// Every link in a plan, with its parent slot and child.
pub fn plan_links(doc: &Document, plan: PlanId, m: &dyn Measure) -> Vec<(ParentRef, NodeId, Vec<Prim>)> {
    let mut out = Vec::new();
    for id in doc.plan_elements(plan) {
        for slot in doc.parent_slots(id) {
            for &child in doc.children_of(slot) {
                out.push((slot, child, link_prims(doc, slot, child, m)));
            }
        }
    }
    out
}

/// Bounds of everything painted in a plan (elements and links).
pub fn plan_bounds(doc: &Document, plan: PlanId, m: &dyn Measure) -> Option<Rect> {
    let mut acc: Option<Rect> = None;
    let mut add = |r: Rect| acc = Some(acc.map_or(r, |a| a.union(&r)));
    for id in doc.plan_elements(plan) {
        add(visual_bounds(doc, id, m));
    }
    for (_, _, prims) in plan_links(doc, plan, m) {
        for p in prims {
            match p {
                Prim::Line(a, b) => add(Rect::from_points(a, b)),
                Prim::DecompositionSymbol(a) => add(Rect { x: a.x - 0.6, y: a.y, w: 1.2, h: 1.5 }),
            }
        }
    }
    acc
}

/// Elements whose box intersects `area` (rubber-band selection).
pub fn elements_in(doc: &Document, plan: PlanId, area: Rect, m: &dyn Measure) -> Vec<NodeId> {
    doc.plan_elements(plan)
        .into_iter()
        .filter(|id| bounds(doc, *id, m).intersects(&area))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchors_follow_web_editor() {
        let mut doc = Document::new();
        let p = doc.add_node(MAIN_PLAN, 10.0, 5.0, ElementType::Problem.new_kind());
        let si = doc.add_node(MAIN_PLAN, 20.0, 20.0, ElementType::Si.new_kind());
        doc.insert_condition(si, None);
        let lp = doc.add_node(MAIN_PLAN, 30.0, 30.0, ElementType::UnboundedLoop.new_kind());
        let m = ApproxMeasure;
        let a = decomposition_anchor(&doc, ParentRef::new(p, 0), &m);
        assert!((a.x - 25.0).abs() < 1e-9 && (a.y - 9.05).abs() < 1e-9);
        assert_eq!(decomposition_anchor(&doc, ParentRef::new(si, 1), &m), Point::new(35.0, 24.3));
        assert_eq!(composition_anchor(&doc, si, &m), Point::new(30.0, 20.0));
        assert_eq!(decomposition_anchor(&doc, ParentRef::new(lp, 0), &m), Point::new(32.0, 34.0));
        doc.link(ParentRef::new(p, 0), si);
        let prims = link_prims(&doc, ParentRef::new(p, 0), si, &m);
        assert_eq!(prims.len(), 2, "close and steep: two parallel lines");
        doc.set_position(si, 60.0, 20.0);
        assert!(matches!(link_prims(&doc, ParentRef::new(p, 0), si, &m)[0], Prim::DecompositionSymbol(_)));
    }
}
