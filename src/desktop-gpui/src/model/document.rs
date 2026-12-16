//! In-memory algorithm document.
//!
//! The document mirrors the web editor's DOM model (`PlanTravail`, `ElementGraphique`,
//! `ElementParent`, `Condition`) as plain data so it can be cloned for undo, analysed
//! and serialized without any UI.
//!
//! Coordinates are kept in the web editor's logical unit ("vw", 1/100 of a reference
//! width) so documents round-trip unchanged.

use serde_json::{Map, Value};

pub type NodeId = usize;
pub type PlanId = usize;

/// The main plan always has id 0.
pub const MAIN_PLAN: PlanId = 0;

/// Default label of a new problem: a no-break space, as in the web editor.
pub const DEFAULT_PROBLEM_LABEL: &str = "\u{a0}";

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub nodes: Vec<Option<Node>>,
    pub plans: Vec<Option<Plan>>,
    pub dictionary: DictionaryData,
}

/// A drawing surface. The main plan has no owner; a sub-plan belongs to the problem
/// that was "décomposé ailleurs".
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub owner: Option<NodeId>,
    /// Every element of the plan, in document (DOM) order. Roots are those without parent.
    pub elements: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub plan: PlanId,
    pub x: f64,
    pub y: f64,
    pub parent: Option<ParentRef>,
    pub kind: Kind,
}

/// Where a child hangs: on a problem/loop (`branch` 0) or on a condition of an
/// alternative structure (`branch` = condition index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParentRef {
    pub node: NodeId,
    pub branch: usize,
}

impl ParentRef {
    pub fn new(node: NodeId, branch: usize) -> Self {
        Self { node, branch }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Problem(Problem),
    Alternative(Alternative),
    Loop(Loop),
    Exit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub procedure: bool,
    pub label: String,
    /// Raw comma-separated text of the "données" field.
    pub inputs: String,
    /// Raw comma-separated text of the "résultats" field.
    pub outputs: String,
    pub children: Vec<NodeId>,
    pub subplan: Option<PlanId>,
}

impl Problem {
    pub fn new(procedure: bool) -> Self {
        Self {
            procedure,
            label: DEFAULT_PROBLEM_LABEL.into(),
            inputs: String::new(),
            outputs: String::new(),
            children: Vec::new(),
            subplan: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alternative {
    /// `Some(expression)` for a switch, `None` for a "si".
    pub switch_expression: Option<String>,
    pub conditions: Vec<Condition>,
}

impl Alternative {
    pub fn is_switch(&self) -> bool {
        self.switch_expression.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Condition {
    pub label: String,
    pub children: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    pub bounds: Option<LoopBounds>,
    pub children: Vec<NodeId>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoopBounds {
    pub variable: String,
    pub lower: String,
    pub upper: String,
    pub step: String,
    pub increasing: bool,
}

impl Default for LoopBounds {
    fn default() -> Self {
        Self {
            variable: "i".into(),
            lower: "BORNE_INF".into(),
            upper: "BORNE_SUP".into(),
            step: "1".into(),
            increasing: true,
        }
    }
}

impl LoopBounds {
    /// `StructureIterativeBornee.etatClassique`: numeric bounds walked one by one in
    /// the natural direction.
    pub fn is_classic(&self) -> bool {
        let (Some(lo), Some(hi)) = (parse_float(&self.lower), parse_float(&self.upper)) else {
            return false;
        };
        let direction = hi - lo;
        if direction == 0.0 {
            return false;
        }
        let unit_step = parse_float(&self.step) == Some(1.0);
        if direction > 0.0 { self.increasing && unit_step } else { !self.increasing && unit_step }
    }

    /// Text shown next to the loop icon.
    pub fn summary_lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!("Pour {} allant", self.variable),
            format!("de {} à {}", self.lower, self.upper),
        ];
        if !self.is_classic() {
            lines.push(format!(
                "par pas {} de {}",
                if self.increasing { "Croissant" } else { "Décroissant" },
                self.step
            ));
        }
        lines
    }
}

/// The data dictionary's persisted part: user-entered types and meanings by name.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DictionaryData {
    pub types: Option<Map<String, Value>>,
    pub meanings: Option<Map<String, Value>>,
}

impl DictionaryData {
    pub fn type_of(&self, name: &str) -> Option<&str> {
        self.types.as_ref()?.get(name)?.as_str()
    }
    pub fn meaning_of(&self, name: &str) -> Option<&str> {
        self.meanings.as_ref()?.get(name)?.as_str()
    }
}

/// JavaScript `parseFloat`: parse the longest numeric prefix after leading whitespace.
pub fn parse_float(text: &str) -> Option<f64> {
    let s = text.trim_start();
    let bytes = s.as_bytes();
    let mut end = 0;
    let mut seen_digit = false;
    let mut seen_dot = false;
    let mut seen_exp = false;
    if end < bytes.len() && (bytes[end] == b'+' || bytes[end] == b'-') {
        end += 1;
    }
    if s[end..].starts_with("Infinity") {
        let v = if s.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY };
        return Some(v);
    }
    let mut valid_end = 0;
    while end < bytes.len() {
        let c = bytes[end];
        if c.is_ascii_digit() {
            seen_digit = true;
            end += 1;
            valid_end = end;
        } else if c == b'.' && !seen_dot && !seen_exp {
            seen_dot = true;
            end += 1;
            if seen_digit {
                valid_end = end;
            }
        } else if (c == b'e' || c == b'E') && seen_digit && !seen_exp {
            let mut look = end + 1;
            if look < bytes.len() && (bytes[look] == b'+' || bytes[look] == b'-') {
                look += 1;
            }
            if look < bytes.len() && bytes[look].is_ascii_digit() {
                seen_exp = true;
                end = look;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    if !seen_digit {
        return None;
    }
    s[..valid_end].trim_end_matches('.').parse::<f64>().ok().or_else(|| s[..valid_end].parse().ok())
}

/// JavaScript `Number.prototype.toString` for finite numbers.
pub fn js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "NaN".into()
        } else if value > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    let abs = value.abs();
    if (1e-6..1e21).contains(&abs) {
        // Rust's shortest round-trip representation matches JS in this range.
        let s = format!("{value}");
        return s;
    }
    // Exponent notation like JS: 1e-7, 1.5e+21
    let s = format!("{value:e}");
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if exp >= 0 { format!("{mantissa}e+{exp}") } else { format!("{mantissa}e{exp}") }
}

pub fn vw(value: f64) -> String {
    format!("{}vw", js_number(value))
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            plans: vec![Some(Plan::default())],
            dictionary: DictionaryData::default(),
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id).and_then(|n| n.as_ref())
    }

    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id).and_then(|n| n.as_mut())
    }

    pub fn exists(&self, id: NodeId) -> bool {
        self.node(id).is_some()
    }

    pub fn plan(&self, id: PlanId) -> Option<&Plan> {
        self.plans.get(id).and_then(|p| p.as_ref())
    }

    pub fn plan_mut(&mut self, id: PlanId) -> Option<&mut Plan> {
        self.plans.get_mut(id).and_then(|p| p.as_mut())
    }

    pub fn plan_ids(&self) -> impl Iterator<Item = PlanId> + '_ {
        self.plans.iter().enumerate().filter_map(|(i, p)| p.as_ref().map(|_| i))
    }

    /// Elements of a plan in document order.
    pub fn plan_elements(&self, plan: PlanId) -> Vec<NodeId> {
        self.plan(plan).map(|p| p.elements.clone()).unwrap_or_default()
    }

    /// Parentless elements of a plan in document order.
    pub fn roots(&self, plan: PlanId) -> Vec<NodeId> {
        self.plan_elements(plan)
            .into_iter()
            .filter(|id| self.node(*id).is_some_and(|n| n.parent.is_none()))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.plan(MAIN_PLAN).is_none_or(|p| p.elements.is_empty())
    }

    /// Children of a parent slot, in link order.
    pub fn children_of(&self, parent: ParentRef) -> &[NodeId] {
        match self.node(parent.node).map(|n| &n.kind) {
            Some(Kind::Problem(p)) => &p.children,
            Some(Kind::Loop(l)) => &l.children,
            Some(Kind::Alternative(a)) => a
                .conditions
                .get(parent.branch)
                .map(|c| c.children.as_slice())
                .unwrap_or(&[]),
            _ => &[],
        }
    }

    pub(crate) fn children_of_mut(&mut self, parent: ParentRef) -> Option<&mut Vec<NodeId>> {
        match self.node_mut(parent.node).map(|n| &mut n.kind) {
            Some(Kind::Problem(p)) => Some(&mut p.children),
            Some(Kind::Loop(l)) => Some(&mut l.children),
            Some(Kind::Alternative(a)) => a.conditions.get_mut(parent.branch).map(|c| &mut c.children),
            _ => None,
        }
    }

    /// Every direct child of a node, all branches included.
    pub fn all_children(&self, id: NodeId) -> Vec<NodeId> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Problem(p)) => p.children.clone(),
            Some(Kind::Loop(l)) => l.children.clone(),
            Some(Kind::Alternative(a)) => a.conditions.iter().flat_map(|c| c.children.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// Children slots a node offers (one per condition for alternatives).
    pub fn parent_slots(&self, id: NodeId) -> Vec<ParentRef> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Problem(_)) | Some(Kind::Loop(_)) => vec![ParentRef::new(id, 0)],
            Some(Kind::Alternative(a)) => (0..a.conditions.len()).map(|b| ParentRef::new(id, b)).collect(),
            _ => Vec::new(),
        }
    }

    /// All descendants (pre-order, children first-level first like `getDescendants`).
    pub fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            for child in self.all_children(cur) {
                if !out.contains(&child) {
                    out.push(child);
                    stack.push(child);
                }
            }
        }
        out
    }

    pub fn ancestors(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.node(id).and_then(|n| n.parent);
        while let Some(p) = cur {
            if out.contains(&p.node) {
                break;
            }
            out.push(p.node);
            cur = self.node(p.node).and_then(|n| n.parent);
        }
        out
    }

    /// `peutEtreDecompose`: can this element (or one of its conditions) take children?
    pub fn can_have_children(&self, id: NodeId) -> bool {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Problem(p)) => p.subplan.is_none(),
            Some(Kind::Loop(_)) | Some(Kind::Alternative(_)) => true,
            _ => false,
        }
    }

    pub fn problem(&self, id: NodeId) -> Option<&Problem> {
        match &self.node(id)?.kind {
            Kind::Problem(p) => Some(p),
            _ => None,
        }
    }

    pub fn problem_mut(&mut self, id: NodeId) -> Option<&mut Problem> {
        match &mut self.node_mut(id)?.kind {
            Kind::Problem(p) => Some(p),
            _ => None,
        }
    }

    pub fn alternative(&self, id: NodeId) -> Option<&Alternative> {
        match &self.node(id)?.kind {
            Kind::Alternative(a) => Some(a),
            _ => None,
        }
    }

    pub fn alternative_mut(&mut self, id: NodeId) -> Option<&mut Alternative> {
        match &mut self.node_mut(id)?.kind {
            Kind::Alternative(a) => Some(a),
            _ => None,
        }
    }

    pub fn loop_mut(&mut self, id: NodeId) -> Option<&mut Loop> {
        match &mut self.node_mut(id)?.kind {
            Kind::Loop(l) => Some(l),
            _ => None,
        }
    }

    /// "Problème le plus haut": the parentless element with the smallest ordinate.
    pub fn topmost_root(&self, plan: PlanId) -> Option<NodeId> {
        let roots = self.roots(plan);
        let mut best = *roots.first()?;
        for id in roots {
            if self.node(id).unwrap().y < self.node(best).unwrap().y {
                best = id;
            }
        }
        Some(best)
    }

    /// Every live node of every plan.
    pub fn all_nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes.iter().enumerate().filter_map(|(i, n)| n.as_ref().map(|n| (i, n)))
    }

    /// The plan chain from the main plan to `plan` (for breadcrumbs).
    pub fn plan_path(&self, plan: PlanId) -> Vec<PlanId> {
        let mut path = vec![plan];
        let mut cur = plan;
        while let Some(owner) = self.plan(cur).and_then(|p| p.owner) {
            let Some(parent_plan) = self.node(owner).map(|n| n.plan) else { break };
            if path.contains(&parent_plan) {
                break;
            }
            path.push(parent_plan);
            cur = parent_plan;
        }
        path.reverse();
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_float_like_js() {
        assert_eq!(parse_float("35.72vw"), Some(35.72));
        assert_eq!(parse_float("  -2vw"), Some(-2.0));
        assert_eq!(parse_float("1e3vw"), Some(1000.0));
        assert_eq!(parse_float(".5"), Some(0.5));
        assert_eq!(parse_float("abc"), None);
        assert_eq!(parse_float("12."), Some(12.0));
        assert_eq!(parse_float("BORNE_INF"), None);
    }

    #[test]
    fn js_number_formatting() {
        assert_eq!(js_number(35.0), "35");
        assert_eq!(js_number(35.72028811524609), "35.72028811524609");
        assert_eq!(js_number(-0.5), "-0.5");
        assert_eq!(js_number(1e-7), "1e-7");
        assert_eq!(js_number(0.000001), "0.000001");
    }
}
