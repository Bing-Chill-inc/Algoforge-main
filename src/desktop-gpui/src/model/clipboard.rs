//! Copy/paste (`Editeur.copy` / `Editeur.paste`): the clipboard holds the web
//! editor's JSON element array, positioned relative to the selection's centre.

use serde_json::Value;

use super::document::*;
use super::format::shift_tree;
use crate::geometry::{Measure, Rect, bounds};

/// Bounding box of the selected elements.
pub fn selection_bounds(doc: &Document, selection: &[NodeId], m: &dyn Measure) -> Option<Rect> {
    selection.iter().map(|id| bounds(doc, *id, m)).reduce(|a, b| a.union(&b))
}

/// The JSON copied to the clipboard: selected roots with their selected
/// descendants, relative to the selection's centre.
pub fn copy_json(doc: &Document, selection: &[NodeId], m: &dyn Measure) -> Vec<Value> {
    let mut items = doc.selection_to_json(selection);
    if let Some(r) = selection_bounds(doc, selection, m) {
        let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        for item in &mut items {
            shift_tree(item, -cx, -cy);
        }
    }
    items
}

/// Parse clipboard text: a JSON element array (or a whole `.af` document).
pub fn parse_clipboard(text: &str) -> Option<Vec<Value>> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    match value {
        Value::Array(items) => Some(items),
        other => super::format::decode_document(other).ok().map(|(_, items)| items),
    }
}

impl Document {
    /// Paste elements around `(x, y)` in `plan`; returns every created element.
    pub fn paste_json(&mut self, plan: PlanId, items: &[Value], x: f64, y: f64) -> Vec<NodeId> {
        let mut items = items.to_vec();
        for item in &mut items {
            shift_tree(item, x, y);
        }
        let before: std::collections::HashSet<NodeId> = self.plan_elements(plan).into_iter().collect();
        self.load_json(plan, &items, false);
        self.plan_elements(plan).into_iter().filter(|id| !before.contains(id)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::ApproxMeasure;
    use crate::model::ElementType;

    #[test]
    fn copy_then_paste_keeps_structure() {
        let mut doc = Document::new();
        let p = doc.add_node(MAIN_PLAN, 10.0, 10.0, ElementType::Problem.new_kind());
        let sw = doc.add_node(MAIN_PLAN, 10.0, 20.0, ElementType::Switch.new_kind());
        let e = doc.add_node(MAIN_PLAN, 12.0, 30.0, ElementType::Exit.new_kind());
        doc.link(ParentRef::new(p, 0), sw);
        doc.link(ParentRef::new(sw, 0), e);
        let json = copy_json(&doc, &[p, sw, e], &ApproxMeasure);
        assert_eq!(json.len(), 1);
        let created = doc.paste_json(MAIN_PLAN, &json, 100.0, 100.0);
        assert_eq!(created.len(), 3);
        let exit = created.iter().find(|id| matches!(doc.node(**id).unwrap().kind, Kind::Exit)).unwrap();
        // The switch branch child is shifted with its structure.
        let n = doc.node(*exit).unwrap();
        assert!((n.x - (12.0 - 25.0 + 100.0)).abs() < 1e-9, "{}", n.x);
        assert!(n.parent.is_some());
    }
}
