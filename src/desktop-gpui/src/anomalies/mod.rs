//! Design-anomaly detection: a port of `front-editeur/src/anomalies`.
//!
//! The rules run on a snapshot built from the exported document JSON, exactly like
//! the web editor. The capture also maps every snapshot path back to the model so
//! the UI can highlight, navigate to and fix findings.

pub mod engine;
pub mod parser;

use std::collections::HashMap;

pub use engine::{Finding, Fix, FixId, Severity, Snapshot, analyze};

use crate::geometry::{Measure, bounds};
use crate::model::{Document, Kind, MAIN_PLAN, NodeId, PlanId};

/// What a snapshot path designates in the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Node(NodeId),
    /// A condition (branch) of an alternative structure.
    Condition(NodeId, usize),
}

impl Target {
    /// The graphical element: a condition resolves to its structure.
    pub fn node(self) -> NodeId {
        match self {
            Target::Node(id) | Target::Condition(id, _) => id,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Capture {
    pub targets: HashMap<String, Target>,
    pub plans: HashMap<String, PlanId>,
}

/// `captureEditorAnalysis`: snapshot + path maps. `viewport` is the visible canvas
/// size in model units at 100 % zoom.
pub fn capture(doc: &Document, m: &dyn Measure, viewport: (f64, f64)) -> (Snapshot, Capture) {
    let json = doc.to_json();
    let base = engine::create_snapshot(&json, Vec::new());
    let mut cap = Capture::default();
    cap.plans.insert(base.roots.path.clone(), MAIN_PLAN);
    map_sequence(doc, &base.roots, &doc.roots(MAIN_PLAN), &mut cap);

    let mut layouts = Vec::new();
    let mut plans: Vec<(&String, &PlanId)> = cap.plans.iter().collect();
    plans.sort();
    for (path, plan) in plans {
        let mut targets: Vec<(&String, NodeId)> = cap
            .targets
            .iter()
            .filter_map(|(p, t)| match t {
                Target::Node(id) if doc.node(*id).is_some_and(|n| n.plan == *plan) => Some((p, *id)),
                _ => None,
            })
            .collect();
        targets.sort();
        let boxes: Vec<_> = targets.iter().map(|(_, id)| bounds(doc, *id, m)).collect();
        let fold = |f: fn(f64, f64) -> f64, g: &dyn Fn(&crate::geometry::Rect) -> f64, init: f64| {
            boxes.iter().map(g).fold(init, f)
        };
        let (min_x, min_y, max_x, max_y) = if boxes.is_empty() {
            (0.0, 0.0, 0.0, 0.0)
        } else {
            (
                fold(f64::min, &|r| r.x, f64::INFINITY),
                fold(f64::min, &|r| r.y, f64::INFINITY),
                fold(f64::max, &|r| r.right(), f64::NEG_INFINITY),
                fold(f64::max, &|r| r.bottom(), f64::NEG_INFINITY),
            )
        };
        layouts.push(engine::PlanLayout {
            path: path.clone(),
            target_paths: targets.iter().map(|(p, _)| (*p).clone()).collect(),
            width: (max_x - min_x).max(0.0),
            height: (max_y - min_y).max(0.0),
            viewport_width: viewport.0,
            viewport_height: viewport.1,
        });
    }
    (engine::create_snapshot(&json, layouts), cap)
}

fn map_sequence(doc: &Document, seq: &engine::Sequence, live: &[NodeId], cap: &mut Capture) {
    for (node, id) in seq.nodes.iter().zip(live) {
        cap.targets.insert(node.path.clone(), Target::Node(*id));
        let Some(n) = doc.node(*id) else { continue };
        match &n.kind {
            Kind::Alternative(a) => {
                for (i, (s, c)) in node.sequences.iter().zip(&a.conditions).enumerate() {
                    cap.targets.insert(s.path.clone(), Target::Condition(*id, i));
                    map_sequence(doc, s, &c.children, cap);
                }
            }
            Kind::Problem(p) => {
                let Some(s) = node.sequences.first() else { continue };
                if s.path.ends_with("/plan")
                    && let Some(sub) = p.subplan
                {
                    cap.plans.insert(s.path.clone(), sub);
                    let top = doc.topmost_root(sub);
                    let children = top.and_then(|t| doc.problem(t)).map(|p| p.children.clone()).unwrap_or_default();
                    map_sequence(doc, s, &children, cap);
                } else {
                    map_sequence(doc, s, &p.children, cap);
                }
            }
            Kind::Loop(l) => {
                if let Some(s) = node.sequences.first() {
                    map_sequence(doc, s, &l.children, cap);
                }
            }
            Kind::Exit => {}
        }
    }
}

/// Analyse a document.
pub fn run(doc: &Document, m: &dyn Measure, viewport: (f64, f64)) -> (Vec<Finding>, Capture) {
    let (snapshot, cap) = capture(doc, m, viewport);
    (analyze(&snapshot), cap)
}

/// Text of the confirmation prompt for fixes that need one.
pub fn confirmation_text(fix: &Fix) -> String {
    let preview = if fix.id == FixId::ConvertIfToSwitch {
        "Aperçu : la structure SI sera remplacée par un switch, sans modifier le contenu des branches."
    } else {
        "Aperçu : les éléments du plan seront automatiquement rapprochés et alignés."
    };
    format!("{preview}\n\nCette opération constituera une seule action annulable. Continuer ?")
}

/// Result of applying a fix to the document.
pub enum FixOutcome {
    /// The document was changed.
    Applied,
    /// The fix asks the editor to prettify this plan.
    Prettify(PlanId),
    /// Nothing could be applied (stale finding).
    NotApplicable,
}

/// `performFix`, on the model. Prettify is delegated to the caller.
pub fn apply_fix(doc: &mut Document, cap: &Capture, finding: &Finding) -> FixOutcome {
    let Some(fix) = &finding.fix else { return FixOutcome::NotApplicable };
    let Some(target) = finding.target_paths.first().and_then(|p| cap.targets.get(p)).copied() else {
        if fix.id == FixId::PrettifyPlan {
            return prettify(cap, fix);
        }
        return FixOutcome::NotApplicable;
    };
    let changed = match fix.id {
        FixId::NormalizeAssignment => {
            let Target::Node(id) = target else { return FixOutcome::NotApplicable };
            let Some(p) = doc.problem_mut(id) else { return FixOutcome::NotApplicable };
            { let next = parser::normalize_assignment(&p.label); set_if_changed(&mut p.label, next) }
        }
        FixId::NormalizeComparison | FixId::NormalizeSwitchCase => {
            let Target::Condition(id, branch) = target else { return FixOutcome::NotApplicable };
            let Some(c) = doc.alternative_mut(id).and_then(|a| a.conditions.get_mut(branch)) else {
                return FixOutcome::NotApplicable;
            };
            let next = if fix.id == FixId::NormalizeComparison {
                parser::normalize_comparison(&c.label)
            } else {
                fix.value.clone().unwrap_or_default()
            };
            set_if_changed(&mut c.label, next)
        }
        FixId::ConvertIfToSwitch => {
            let Target::Node(id) = target else { return FixOutcome::NotApplicable };
            let variable = fix.variable.clone().unwrap_or_default();
            !variable.is_empty() && replace_if_with_switch(doc, id, &variable, &fix.values)
        }
        FixId::PrettifyPlan => return prettify(cap, fix),
    };
    if changed { FixOutcome::Applied } else { FixOutcome::NotApplicable }
}

fn prettify(cap: &Capture, fix: &Fix) -> FixOutcome {
    match fix.plan_path.as_ref().and_then(|p| cap.plans.get(p)) {
        Some(plan) => FixOutcome::Prettify(*plan),
        None => FixOutcome::NotApplicable,
    }
}

fn set_if_changed(slot: &mut String, next: String) -> bool {
    if next.is_empty() || next == *slot {
        return false;
    }
    *slot = next;
    true
}

/// `replaceIfWithSwitch`.
pub fn replace_if_with_switch(doc: &mut Document, id: NodeId, variable: &str, values: &[String]) -> bool {
    let Some(alt) = doc.alternative(id) else { return false };
    if alt.is_switch() {
        return false;
    }
    let mut labels = Vec::new();
    let mut index = 0;
    for c in &alt.conditions {
        if c.label.trim().to_lowercase() == "sinon" {
            labels.push("Sinon".to_owned());
            continue;
        }
        match values.get(index) {
            Some(v) if !v.is_empty() => labels.push(v.clone()),
            _ => return false,
        }
        index += 1;
    }
    if index != values.len() {
        return false;
    }
    let alt = doc.alternative_mut(id).unwrap();
    alt.switch_expression = Some(variable.to_owned());
    for (c, l) in alt.conditions.iter_mut().zip(labels) {
        c.label = l;
    }
    true
}

/// `StructureSi.detecterPotentielTransformationSwitch` + the values the context
/// menu passes to `replaceIfWithSwitch`.
pub fn switch_candidate(doc: &Document, id: NodeId) -> Option<(String, Vec<String>)> {
    let alt = doc.alternative(id)?;
    if alt.is_switch() || alt.conditions.len() < 3 {
        return None;
    }
    let first = &alt.conditions[0].label;
    let variable = first.contains('=').then(|| first.split('=').next().unwrap_or("").trim().to_owned());
    let mut values = Vec::new();
    for c in &alt.conditions {
        let label = &c.label;
        let lower = label.to_lowercase();
        if lower.contains("sinon") {
            continue;
        }
        if !label.contains('=') || lower.contains("ou") || lower.contains("et") {
            return None;
        }
        if variable.as_deref() != Some(label.split('=').next().unwrap_or("").trim()) {
            return None;
        }
        values.push(label.split('=').nth(1).unwrap_or("").trim().to_owned());
    }
    Some((variable?, values))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::ApproxMeasure;
    use crate::model::format::parse_document_text;
    use serde_json::json;

    fn doc(v: serde_json::Value) -> Document {
        Document::from_json(&parse_document_text(&v.to_string()).unwrap())
    }

    fn rules(doc: &Document) -> Vec<&'static str> {
        run(doc, &ApproxMeasure, (1000.0, 1000.0)).0.iter().map(|f| f.rule_id).collect()
    }

    #[test]
    fn assignment_fix_roundtrip() {
        let mut d = doc(json!([
            {"typeElement":"Probleme","abscisse":"0vw","ordonnee":"0vw","libelle":"x = 1","listeDonnes":[],"listeResultats":[],"enfants":[]}
        ]));
        let (findings, cap) = run(&d, &ApproxMeasure, (1000.0, 1000.0));
        let f = findings.iter().find(|f| f.rule_id == "invalid-assignment-syntax").expect("finding");
        assert!(matches!(apply_fix(&mut d, &cap, f), FixOutcome::Applied));
        let label = d.problem(d.roots(MAIN_PLAN)[0]).unwrap().label.clone();
        assert_eq!(label, "x ← 1");
        assert!(!rules(&d).contains(&"invalid-assignment-syntax"));
    }

    #[test]
    fn exit_outside_loop_and_switch_conversion() {
        let mut d = doc(json!([
            {"typeElement":"ConditionSortie","abscisse":"0vw","ordonnee":"0vw"},
            {"typeElement":"StructureSi","abscisse":"40vw","ordonnee":"0vw","conditions":[
                {"typeElement":"Condition","libelle":"c = 1","enfants":[]},
                {"typeElement":"Condition","libelle":"c = 2","enfants":[]},
                {"typeElement":"Condition","libelle":"c = 3","enfants":[]},
                {"typeElement":"Condition","libelle":"sinon","enfants":[]}
            ]}
        ]));
        let (findings, cap) = run(&d, &ApproxMeasure, (1000.0, 1000.0));
        let ids: Vec<_> = findings.iter().map(|f| f.rule_id).collect();
        assert!(ids.contains(&"exit-outside-loop"));
        let f = findings.iter().find(|f| f.rule_id == "if-prefer-switch").expect("if-prefer-switch");
        assert!(matches!(apply_fix(&mut d, &cap, f), FixOutcome::Applied));
        let alt = d.alternative(d.roots(MAIN_PLAN)[1]).unwrap();
        assert_eq!(alt.switch_expression.as_deref(), Some("c"));
        let labels: Vec<_> = alt.conditions.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["1", "2", "3", "Sinon"]);
    }

    #[test]
    fn plan_too_large_targets_plan() {
        let d = doc(json!([
            {"typeElement":"Probleme","abscisse":"0vw","ordonnee":"0vw","libelle":"a","listeDonnes":[],"listeResultats":[],"enfants":[]},
            {"typeElement":"Probleme","abscisse":"500vw","ordonnee":"0vw","libelle":"b","listeDonnes":[],"listeResultats":[],"enfants":[]}
        ]));
        let (findings, cap) = run(&d, &ApproxMeasure, (100.0, 50.0));
        let f = findings.iter().find(|f| f.rule_id == "plan-too-large").expect("plan-too-large");
        assert_eq!(f.fix.as_ref().unwrap().plan_path.as_deref(), Some("plan:root"));
        assert_eq!(cap.plans["plan:root"], MAIN_PLAN);
    }

    #[test]
    fn library_algorithms_analyse_without_panic() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../front-editeur/src/Bibliotheque");
        let mut count = 0;
        for cat in std::fs::read_dir(root).unwrap().flatten() {
            let Ok(subs) = std::fs::read_dir(cat.path()) else { continue };
            for sub in subs.flatten() {
                let path = sub.path().join("algo.json");
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                let d = Document::from_json(&parse_document_text(&text).unwrap());
                let (findings, cap) = run(&d, &ApproxMeasure, (100.0, 50.0));
                for f in &findings {
                    for p in &f.target_paths {
                        assert!(cap.targets.contains_key(p), "{p} unmapped in {}", path.display());
                    }
                }
                count += 1;
            }
        }
        assert!(count > 10);
    }
}
