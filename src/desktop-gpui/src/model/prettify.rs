//! Automatic layout: a port of `Editeur.reorganiserDispositionAlgoV2` and helpers.
//!
//! The algorithm lays every tree out top-down, compacts siblings, keeps exit
//! conditions from overlapping their neighbours and re-centres the forest.

use crate::geometry::{Measure, size};
use crate::model::{Document, Kind, NodeId, PlanId, vw};

struct Config {
    ecart_horizontal: f64,
    ecart_horizontal_conditions: f64,
    ecart_vertical: f64,
    largeur_min_noeud: f64,
    largeur_constante_sortie: f64,
    largeur_min_branche_condition: f64,
    facteur_largeur_general: f64,
    facteur_largeur_probleme: f64,
    facteur_largeur_entete_condition: f64,
    marge_noeud: f64,
    marge_entete_condition: f64,
    marge_gauche: f64,
    largeur_disponible: f64,
    position_haute: f64,
    ecart_horizontal_compact: f64,
    ecart_horizontal_conditions_compact: f64,
    largeur_min_empreinte_noeud: f64,
    facteur_empreinte_general: f64,
    facteur_empreinte_probleme: f64,
    facteur_empreinte_probleme_partiel: f64,
    facteur_empreinte_probleme_sans_dr: f64,
    largeur_empreinte_sortie_constante: f64,
    ecart_securite_condition_sortie: f64,
}

const CONFIG: Config = Config {
    ecart_horizontal: 0.7,
    ecart_horizontal_conditions: 0.55,
    ecart_vertical: 9.0,
    largeur_min_noeud: 2.2,
    largeur_constante_sortie: 4.0,
    largeur_min_branche_condition: 2.8,
    facteur_largeur_general: 0.56,
    facteur_largeur_probleme: 0.52,
    facteur_largeur_entete_condition: 0.5,
    marge_noeud: 0.2,
    marge_entete_condition: 0.2,
    marge_gauche: 2.0,
    largeur_disponible: 92.0,
    position_haute: 3.0,
    ecart_horizontal_compact: 0.25,
    ecart_horizontal_conditions_compact: 0.2,
    largeur_min_empreinte_noeud: 1.6,
    facteur_empreinte_general: 0.7,
    facteur_empreinte_probleme: 0.7,
    facteur_empreinte_probleme_partiel: 0.58,
    facteur_empreinte_probleme_sans_dr: 0.5,
    largeur_empreinte_sortie_constante: 4.0,
    ecart_securite_condition_sortie: 0.08,
};

#[derive(Clone, Copy, PartialEq)]
enum Type {
    Problem,
    Alternative,
    Other,
    Exit,
}

struct Cond {
    header_width: f64,
    children: Vec<LNode>,
    forest_width: f64,
    branch_width: f64,
    centre: Option<f64>,
}

struct LNode {
    id: NodeId,
    ty: Type,
    x: f64,
    y: f64,
    /// Measured box width; 0 when laying out raw JSON (no rendered element).
    measured: f64,
    /// `obtenirLargeurReferenceNoeudMiseEnPage`.
    reference: f64,
    problem_coef: f64,
    children: Vec<LNode>,
    conditions: Vec<Cond>,
    // layout
    node_width: f64,
    subtree_width: f64,
    inner_width: f64,
}

#[derive(Clone, Copy)]
struct Bounds {
    min: f64,
    max: f64,
}

impl Bounds {
    const EMPTY: Bounds = Bounds { min: f64::INFINITY, max: f64::NEG_INFINITY };
    fn merge(self, o: Bounds) -> Bounds {
        Bounds { min: self.min.min(o.min), max: self.max.max(o.max) }
    }
    fn finite(self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }
}

fn list_is_empty(text: &str) -> bool {
    text.split(',').all(|e| e.replace('\u{a0}', " ").trim().is_empty())
}

fn build(doc: &Document, id: NodeId, m: &dyn Measure, measured_mode: bool) -> LNode {
    let node = doc.node(id).expect("live node");
    let (measured, _) = size(&node.kind, m);
    let measured = if measured_mode { measured } else { 0.0 };
    let reference = match &node.kind {
        Kind::Problem(_) => 30.0,
        Kind::Alternative(a) if a.is_switch() => 14.0,
        Kind::Alternative(_) => 12.0,
        Kind::Loop(l) if l.bounds.is_some() => 10.0,
        Kind::Loop(_) => 8.0,
        Kind::Exit => 6.0,
    };
    let mut l = LNode {
        id,
        ty: Type::Other,
        x: node.x,
        y: node.y,
        measured,
        reference,
        problem_coef: 1.0,
        children: Vec::new(),
        conditions: Vec::new(),
        node_width: 0.0,
        subtree_width: 0.0,
        inner_width: 0.0,
    };
    match &node.kind {
        Kind::Problem(p) => {
            l.ty = Type::Problem;
            let (a, b) = (list_is_empty(&p.inputs), list_is_empty(&p.outputs));
            l.problem_coef = if a && b {
                0.5
            } else if a || b {
                0.75
            } else {
                1.0
            };
            l.children = p.children.iter().map(|c| build(doc, *c, m, measured_mode)).collect();
        }
        Kind::Alternative(a) => {
            l.ty = Type::Alternative;
            l.conditions = a
                .conditions
                .iter()
                .map(|c| Cond {
                    header_width: if measured_mode { crate::geometry::CONDITION_WIDTH } else { 0.0 },
                    children: c.children.iter().map(|c| build(doc, *c, m, measured_mode)).collect(),
                    forest_width: 0.0,
                    branch_width: 0.0,
                    centre: None,
                })
                .collect();
        }
        Kind::Loop(lp) => l.children = lp.children.iter().map(|c| build(doc, *c, m, measured_mode)).collect(),
        Kind::Exit => l.ty = Type::Exit,
    }
    l
}

fn header_width(c: &Cond, k: &Config) -> f64 {
    if c.header_width > 0.0 {
        k.largeur_min_branche_condition
            .max(c.header_width * k.facteur_largeur_entete_condition + k.marge_entete_condition)
    } else {
        k.largeur_min_branche_condition
    }
}

fn node_width(n: &LNode, k: &Config) -> f64 {
    let factor = match n.ty {
        Type::Exit => return k.largeur_constante_sortie,
        Type::Problem => k.facteur_largeur_probleme * n.problem_coef,
        _ => k.facteur_largeur_general,
    };
    let base = if n.measured > 0.0 { n.measured } else { n.reference };
    k.largeur_min_noeud.max(base * factor + k.marge_noeud)
}

fn layout_forest(forest: &mut [LNode], k: &Config) -> f64 {
    let len = forest.len();
    let mut width = 0.0;
    for (i, n) in forest.iter_mut().enumerate() {
        layout_node(n, k);
        width += n.subtree_width;
        if i + 1 < len {
            width += k.ecart_horizontal;
        }
    }
    width
}

fn layout_node(n: &mut LNode, k: &Config) {
    n.node_width = node_width(n, k);
    if n.ty == Type::Alternative {
        let count = n.conditions.len();
        let mut total = 0.0;
        for (i, c) in n.conditions.iter_mut().enumerate() {
            c.forest_width = layout_forest(&mut c.children, k);
            c.branch_width = k.largeur_min_branche_condition.max(header_width(c, k)).max(c.forest_width);
            total += c.branch_width;
            if i + 1 < count {
                total += k.ecart_horizontal_conditions;
            }
        }
        n.inner_width = total;
    } else {
        n.inner_width = layout_forest(&mut n.children, k);
    }
    n.subtree_width = n.node_width.max(n.inner_width);
}

fn apply_forest(forest: &mut [LNode], left: f64, top: f64, k: &Config) {
    let mut cursor = left;
    for n in forest {
        apply_node(n, cursor, top, k);
        cursor += n.subtree_width + k.ecart_horizontal;
    }
}

fn apply_node(n: &mut LNode, left: f64, top: f64, k: &Config) {
    n.x = left + (n.subtree_width - n.node_width) / 2.0;
    n.y = top;
    let next = top + k.ecart_vertical;
    if n.ty != Type::Alternative {
        if n.inner_width <= 0.0 {
            return;
        }
        let (subtree, inner) = (n.subtree_width, n.inner_width);
        if n.children.len() == 1 {
            let child = &mut n.children[0];
            let l = left + (subtree - child.subtree_width) / 2.0;
            apply_node(child, l, next, k);
            return;
        }
        apply_forest(&mut n.children, left + (subtree - inner) / 2.0, next, k);
        return;
    }
    if n.inner_width <= 0.0 {
        return;
    }
    let mut cursor = left + (n.subtree_width - n.inner_width) / 2.0;
    for c in &mut n.conditions {
        c.centre = Some(cursor + c.branch_width / 2.0);
        if c.forest_width > 0.0 && !c.children.is_empty() {
            if c.children.len() == 1 {
                let child = &mut c.children[0];
                let l = cursor + (c.branch_width - child.subtree_width) / 2.0;
                apply_node(child, l, next, k);
            } else {
                let l = cursor + (c.branch_width - c.forest_width) / 2.0;
                apply_forest(&mut c.children, l, next, k);
            }
        }
        cursor += c.branch_width + k.ecart_horizontal_conditions;
    }
}

fn footprint(n: &LNode, k: &Config, strict: bool) -> f64 {
    if n.ty == Type::Exit {
        return k.largeur_min_empreinte_noeud.max(if strict {
            k.largeur_constante_sortie
        } else {
            k.largeur_empreinte_sortie_constante
        });
    }
    if n.measured > 0.0 {
        if strict {
            return k.largeur_min_empreinte_noeud.max(n.measured);
        }
        let factor = if n.ty == Type::Problem {
            if n.problem_coef <= 0.5 {
                k.facteur_empreinte_probleme_sans_dr
            } else if n.problem_coef < 1.0 {
                k.facteur_empreinte_probleme_partiel
            } else {
                k.facteur_empreinte_probleme
            }
        } else {
            k.facteur_empreinte_general
        };
        return k.largeur_min_empreinte_noeud.max(n.measured * factor);
    }
    if n.node_width > 0.0 {
        return k.largeur_min_empreinte_noeud.max(n.node_width);
    }
    k.largeur_min_empreinte_noeud
}

fn centre(n: &LNode) -> f64 {
    n.x + n.node_width / 2.0
}

fn node_bounds(n: &LNode, k: &Config, strict: bool) -> Bounds {
    let c = centre(n);
    let w = footprint(n, k, strict);
    Bounds { min: c - w / 2.0, max: c + w / 2.0 }
}

fn subtree_bounds(n: &LNode, k: &Config, strict: bool) -> Bounds {
    let mut b = node_bounds(n, k, strict);
    for c in &n.children {
        b = b.merge(subtree_bounds(c, k, strict));
    }
    for cond in &n.conditions {
        for c in &cond.children {
            b = b.merge(subtree_bounds(c, k, strict));
        }
        if let Some(centre) = cond.centre {
            let w = header_width(cond, k);
            b = b.merge(Bounds { min: centre - w / 2.0, max: centre + w / 2.0 });
        }
    }
    b
}

fn forest_bounds(forest: &[LNode], k: &Config, strict: bool) -> Bounds {
    forest.iter().fold(Bounds::EMPTY, |b, n| b.merge(subtree_bounds(n, k, strict)))
}

fn shift(n: &mut LNode, dx: f64) {
    if !dx.is_finite() || dx.abs() < 0.0001 {
        return;
    }
    n.x += dx;
    for c in &mut n.children {
        shift(c, dx);
    }
    for cond in &mut n.conditions {
        if let Some(c) = &mut cond.centre {
            *c += dx;
        }
        for c in &mut cond.children {
            shift(c, dx);
        }
    }
}

fn shift_forest(forest: &mut [LNode], dx: f64) {
    if !dx.is_finite() || dx.abs() < 0.0001 {
        return;
    }
    for n in forest {
        shift(n, dx);
    }
}

fn shift_condition(cond: &mut Cond, dx: f64) {
    if !dx.is_finite() || dx.abs() < 0.0001 {
        return;
    }
    if let Some(c) = &mut cond.centre {
        *c += dx;
    }
    for c in &mut cond.children {
        shift(c, dx);
    }
}

fn align_single(parent_centre: f64, child: &mut LNode) {
    let dx = parent_centre - centre(child);
    shift(child, dx);
}

fn compact_siblings(siblings: &mut [LNode], k: &Config, gap: f64) {
    for i in 1..siblings.len() {
        let prev = subtree_bounds(&siblings[i - 1], k, false);
        let cur = subtree_bounds(&siblings[i], k, false);
        shift(&mut siblings[i], prev.max + gap - cur.min);
    }
}

fn exit_overlap_siblings(siblings: &mut [LNode], k: &Config) {
    for i in 1..siblings.len() {
        if siblings[i - 1].ty != Type::Exit && siblings[i].ty != Type::Exit {
            continue;
        }
        let prev = node_bounds(&siblings[i - 1], k, true);
        let cur = node_bounds(&siblings[i], k, true);
        let correction = prev.max + k.ecart_securite_condition_sortie - cur.min;
        if correction > 0.0 {
            shift(&mut siblings[i], correction);
        }
    }
}

fn exit_overlap_node(n: &mut LNode, k: &Config) {
    exit_overlap_siblings(&mut n.children, k);
    for c in &mut n.children {
        exit_overlap_node(c, k);
    }
    for cond in &mut n.conditions {
        exit_overlap_siblings(&mut cond.children, k);
        for c in &mut cond.children {
            exit_overlap_node(c, k);
        }
    }
}

fn condition_bounds(cond: &Cond, k: &Config, strict: bool) -> Bounds {
    if !cond.children.is_empty() {
        return forest_bounds(&cond.children, k, strict);
    }
    match cond.centre {
        Some(c) => {
            let w = header_width(cond, k);
            Bounds { min: c - w / 2.0, max: c + w / 2.0 }
        }
        None => Bounds::EMPTY,
    }
}

fn compact_conditions(n: &mut LNode, k: &Config) {
    if n.conditions.is_empty() {
        return;
    }
    for cond in &mut n.conditions {
        if cond.children.len() > 1 {
            compact_siblings(&mut cond.children, k, k.ecart_horizontal_compact);
        } else if cond.children.len() == 1
            && let Some(c) = cond.centre
        {
            align_single(c, &mut cond.children[0]);
        }
    }
    for i in 1..n.conditions.len() {
        let prev = condition_bounds(&n.conditions[i - 1], k, false);
        let cur = condition_bounds(&n.conditions[i], k, false);
        shift_condition(&mut n.conditions[i], prev.max + k.ecart_horizontal_conditions_compact - cur.min);
    }
}

fn recentre_children(n: &mut LNode, k: &Config) {
    if n.children.is_empty() {
        return;
    }
    let b = forest_bounds(&n.children, k, false);
    if !b.finite() {
        return;
    }
    let dx = centre(n) - (b.min + b.max) / 2.0;
    shift_forest(&mut n.children, dx);
}

fn recentre_conditions(n: &mut LNode, k: &Config) {
    if n.conditions.is_empty() {
        return;
    }
    let b = n.conditions.iter().fold(Bounds::EMPTY, |b, c| b.merge(condition_bounds(c, k, false)));
    if !b.finite() {
        return;
    }
    let dx = centre(n) - (b.min + b.max) / 2.0;
    for c in &mut n.conditions {
        shift_condition(c, dx);
    }
}

fn compact_node(n: &mut LNode, k: &Config) {
    for c in &mut n.children {
        compact_node(c, k);
    }
    for cond in &mut n.conditions {
        for c in &mut cond.children {
            compact_node(c, k);
        }
    }
    if n.children.len() > 1 {
        compact_siblings(&mut n.children, k, k.ecart_horizontal_compact);
    } else if n.children.len() == 1 {
        let c = centre(n);
        align_single(c, &mut n.children[0]);
    }
    if n.ty == Type::Alternative {
        compact_conditions(n, k);
        recentre_conditions(n, k);
    }
    recentre_children(n, k);
}

/// `reorganiserDispositionAlgoV2` on an in-memory forest.
fn reorganise(roots: &mut [LNode]) {
    let k = &CONFIG;
    if roots.is_empty() {
        return;
    }
    let width = layout_forest(roots, k);
    let mut left = k.marge_gauche;
    if width < k.largeur_disponible {
        left += (k.largeur_disponible - width) / 2.0;
    }
    apply_forest(roots, left, k.position_haute, k);
    // compacterDispositionV2
    for r in roots.iter_mut() {
        compact_node(r, k);
    }
    compact_siblings(roots, k, k.ecart_horizontal_compact);
    // appliquerAntiChevauchementConditionSortieV2
    exit_overlap_siblings(roots, k);
    for r in roots.iter_mut() {
        exit_overlap_node(r, k);
    }
    // recentrerDispositionV2
    let b = forest_bounds(roots, k, false);
    if b.finite() {
        let total = b.max - b.min;
        let mut target = k.marge_gauche;
        if total < k.largeur_disponible {
            target += (k.largeur_disponible - total) / 2.0;
        }
        shift_forest(roots, target - b.min);
    }
}

fn collect(n: &LNode, out: &mut Vec<(NodeId, f64, f64)>) {
    out.push((n.id, n.x, n.y));
    for c in &n.children {
        collect(c, out);
    }
    for cond in &n.conditions {
        for c in &cond.children {
            collect(c, out);
        }
    }
}

impl Document {
    /// `prettifyPlanActif`: lays out every tree of `plan`. Returns whether any
    /// element moved.
    pub fn prettify_plan(&mut self, plan: PlanId, m: &dyn Measure) -> bool {
        self.layout_plan(plan, m, true)
    }

    /// `reorganiserDispositionAlgoV2` applied to raw JSON (reference sizes), as the
    /// Tabula Rasa import does before the document is rendered.
    pub fn layout_with_reference_sizes(&mut self, plan: PlanId) -> bool {
        self.layout_plan(plan, &crate::geometry::ApproxMeasure, false)
    }

    fn layout_plan(&mut self, plan: PlanId, m: &dyn Measure, measured: bool) -> bool {
        let mut forest: Vec<LNode> = self.roots(plan).into_iter().map(|id| build(self, id, m, measured)).collect();
        if forest.is_empty() {
            return false;
        }
        reorganise(&mut forest);
        let mut moves = Vec::new();
        for n in &forest {
            collect(n, &mut moves);
        }
        let mut moved = false;
        for (id, x, y) in moves {
            let Some(node) = self.node_mut(id) else { continue };
            // Positions are stored as "<n>vw" strings in the web editor.
            let (x, y) = (vw(x), vw(y));
            if vw(node.x) != x || vw(node.y) != y {
                moved = true;
            }
            node.x = crate::model::parse_float(&x).unwrap_or(node.x);
            node.y = crate::model::parse_float(&y).unwrap_or(node.y);
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use crate::geometry::{ApproxMeasure, bounds};
    use crate::model::{Document, MAIN_PLAN, format::parse_document_text};

    #[test]
    fn prettify_is_deterministic_and_idempotent() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../front-editeur/src/Bibliotheque");
        for cat in std::fs::read_dir(root).unwrap().flatten() {
            let Ok(subs) = std::fs::read_dir(cat.path()) else { continue };
            for sub in subs.flatten() {
                let Ok(text) = std::fs::read_to_string(sub.path().join("algo.json")) else { continue };
                let mut d = Document::from_json(&parse_document_text(&text).unwrap());
                d.prettify_plan(MAIN_PLAN, &ApproxMeasure);
                let once = d.clone();
                assert!(!d.prettify_plan(MAIN_PLAN, &ApproxMeasure), "{}", sub.path().display());
                assert_eq!(once, d);
                for id in d.plan_elements(MAIN_PLAN) {
                    let b = bounds(&d, id, &ApproxMeasure);
                    assert!(b.x.is_finite() && b.y >= 3.0 - 1e-9);
                }
            }
        }
    }
}

#[cfg(test)]
mod web_parity {
    use crate::model::{Document, MAIN_PLAN, format::parse_document_text};
    use serde_json::Value;

    fn walk(n: &Value, out: &mut Vec<(f64, f64)>) {
        let f = |k: &str| n[k].as_str().and_then(crate::model::parse_float).unwrap_or(f64::NAN);
        out.push((f("abscisse"), f("ordonnee")));
        for c in n["enfants"].as_array().into_iter().flatten() {
            walk(c, out);
        }
        for cond in n["conditions"].as_array().into_iter().flatten() {
            for c in cond["enfants"].as_array().into_iter().flatten() {
                walk(c, out);
            }
        }
    }

    /// Positions match the web editor's `reorganiserDispositionAlgoV2` on every library
    /// algorithm (fixture produced by `tools/web-prettify-fixture.ts`).
    #[test]
    fn matches_web_layout_on_library() {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let fixture: serde_json::Map<String, Value> =
            serde_json::from_str(&std::fs::read_to_string(base.join("tests/fixtures/web_prettify.json")).unwrap()).unwrap();
        assert!(fixture.len() > 40);
        for (name, expected) in &fixture {
            let path = base.join("../front-editeur/src/Bibliotheque").join(name).join("algo.json");
            let mut d = Document::from_json(&parse_document_text(&std::fs::read_to_string(path).unwrap()).unwrap());
            d.layout_with_reference_sizes(MAIN_PLAN);
            let mut got = Vec::new();
            for n in d.to_json().iter().filter(|n| n["typeElement"] != "DictionnaireDonnee") {
                walk(n, &mut got);
            }
            let expected: Vec<(f64, f64)> =
                expected.as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())).collect();
            assert_eq!(got.len(), expected.len(), "{name}");
            for (g, e) in got.iter().zip(&expected) {
                assert!((g.0 - e.0).abs() < 1e-6 && (g.1 - e.1).abs() < 1e-6, "{name}: {g:?} != {e:?}");
            }
        }
    }
}
