//! Port of `anomalies/snapshot.ts` and `anomalies/engine.ts`.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::parser::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Problem,
    Procedure,
    If,
    Switch,
    BoundedLoop,
    UnboundedLoop,
    Exit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    pub path: String,
    pub label: Option<String>,
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub path: String,
    pub kind: NodeKind,
    pub label: Option<String>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub expression: Option<String>,
    pub iterator: Option<String>,
    pub lower_bound: Option<String>,
    pub upper_bound: Option<String>,
    pub step: Option<String>,
    pub increasing: Option<bool>,
    pub sequences: Vec<Sequence>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanLayout {
    pub path: String,
    pub target_paths: Vec<String>,
    pub width: f64,
    pub height: f64,
    pub viewport_width: f64,
    pub viewport_height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub roots: Sequence,
    pub dictionary: Vec<(String, Option<String>)>,
    pub layouts: Vec<PlanLayout>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FixId {
    NormalizeAssignment,
    NormalizeComparison,
    NormalizeSwitchCase,
    ConvertIfToSwitch,
    PrettifyPlan,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fix {
    pub id: FixId,
    pub label: &'static str,
    pub requires_confirmation: bool,
    /// `value` (switch case), `variable` + `values` (if → switch), `planPath`.
    pub value: Option<String>,
    pub variable: Option<String>,
    pub values: Vec<String>,
    pub plan_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub fingerprint: String,
    pub rule_id: &'static str,
    pub severity: Severity,
    pub title: &'static str,
    pub message: String,
    pub explanation: &'static str,
    pub evidence: Option<String>,
    pub suggestion: &'static str,
    pub target_paths: Vec<String>,
    pub fix: Option<Fix>,
}

// -------------------------------------------------------------------------------
// Snapshot

fn clean(v: Option<&str>) -> Option<String> {
    let n = v?.replace('\u{a0}', " ");
    let n = n.trim();
    (!n.is_empty()).then(|| n.to_owned())
}

fn as_string(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => n.as_f64().map(crate::model::js_number),
        _ => None,
    }
}

fn records(v: Option<&Value>) -> Vec<&Map<String, Value>> {
    v.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_object).collect()).unwrap_or_default()
}

fn names(v: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(items)) = v else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| match item {
            Value::String(s) => clean(Some(s)).map(|_| s.trim().to_owned()),
            Value::Object(o) => {
                let name = as_string(o.get("nom").or_else(|| o.get("_nom")).or_else(|| o.get("name")));
                clean(name.as_deref()).map(|_| name.unwrap().trim().to_owned())
            }
            _ => None,
        })
        .collect()
}

fn node_kind(v: Option<&Value>) -> Option<NodeKind> {
    Some(match v?.as_str()? {
        "Probleme" => NodeKind::Problem,
        "Procedure" => NodeKind::Procedure,
        "StructureSi" => NodeKind::If,
        "StructureSwitch" => NodeKind::Switch,
        "StructureIterativeBornee" => NodeKind::BoundedLoop,
        "StructureIterativeNonBornee" => NodeKind::UnboundedLoop,
        "ConditionSortie" => NodeKind::Exit,
        _ => return None,
    })
}

fn create_sequence(recs: &[&Map<String, Value>], path: &str, label: Option<&str>) -> Sequence {
    let mut nodes = Vec::new();
    for (i, r) in recs.iter().enumerate() {
        if let Some(n) = create_node(r, &format!("{path}/n{i}")) {
            nodes.push(n);
        }
    }
    Sequence { path: path.to_owned(), label: clean(label), nodes }
}

fn create_node(r: &Map<String, Value>, path: &str) -> Option<Node> {
    let kind = node_kind(r.get("typeElement"))?;
    let children = records(r.get("enfants"));
    let sequences = if matches!(kind, NodeKind::If | NodeKind::Switch) {
        records(r.get("conditions"))
            .iter()
            .enumerate()
            .map(|(i, c)| create_sequence(&records(c.get("enfants")), &format!("{path}/b{i}"), as_string(c.get("libelle")).as_deref()))
            .collect()
    } else if !children.is_empty() {
        let plan_path = if r.get("estDecomposeAilleurs") == Some(&Value::Bool(true)) {
            format!("{path}/plan")
        } else {
            format!("{path}/s0")
        };
        vec![create_sequence(&children, &plan_path, None)]
    } else {
        Vec::new()
    };
    let text = |k: &str| clean(as_string(r.get(k)).as_deref());
    Some(Node {
        path: path.to_owned(),
        kind,
        label: text("libelle"),
        inputs: names(r.get("listeDonnes")),
        outputs: names(r.get("listeResultats")),
        expression: text("expressionATester"),
        iterator: text("variableAIterer"),
        lower_bound: text("borneInferieure"),
        upper_bound: text("borneSuperieure"),
        step: text("pas"),
        increasing: r.get("croissant").and_then(Value::as_bool),
        sequences,
    })
}

/// `createAnalysisSnapshot`.
pub fn create_snapshot(document: &[Value], layouts: Vec<PlanLayout>) -> Snapshot {
    let recs: Vec<&Map<String, Value>> = document.iter().filter_map(Value::as_object).collect();
    let dict = recs.iter().find(|r| r.get("typeElement").and_then(Value::as_str) == Some("DictionnaireDonnee"));
    let roots: Vec<&Map<String, Value>> = recs
        .iter()
        .copied()
        .filter(|r| r.get("typeElement").and_then(Value::as_str) != Some("DictionnaireDonnee"))
        .collect();
    let dictionary = dict
        .and_then(|d| d.get("types").or_else(|| d.get("contenu")))
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(k, _)| !k.trim().is_empty())
                .map(|(k, v)| (k.trim().to_owned(), v.as_str().map(str::to_owned)))
                .collect()
        })
        .unwrap_or_default();
    Snapshot { roots: create_sequence(&roots, "plan:root", None), dictionary, layouts }
}

// -------------------------------------------------------------------------------
// Engine

struct Indexed<'a> {
    node: &'a Node,
    sequence: &'a Sequence,
    index: usize,
    ancestors: Vec<&'a Node>,
    loops: Vec<&'a Node>,
    in_alternative: bool,
}

struct State<'a> {
    snapshot: &'a Snapshot,
    indexed: Vec<Indexed<'a>>,
    by_path: HashMap<&'a str, usize>,
    available_before: HashMap<String, HashSet<String>>,
    root_paths: HashSet<&'a str>,
    known: Vec<String>,
}

type RuleFn = fn(&State) -> Vec<Finding>;

const RULES: [(&str, Severity, &str, RuleFn); 18] = [
    ("magic-input", Severity::Error, "Donnée magique", find_magic_inputs),
    ("unused-input", Severity::Error, "Donnée inutilisée", find_unused_inputs),
    ("unused-output", Severity::Error, "Résultat inutilisé", find_unused_outputs),
    ("magic-variable", Severity::Error, "Variable magique", find_magic_variables),
    ("exit-outside-loop", Severity::Error, "Arrêt hors itération", find_exits_outside_loops),
    ("exit-in-bounded-loop", Severity::Error, "Arrêt dans une itération bornée", find_exits_in_bounded_loops),
    ("unreachable-after-exit", Severity::Warning, "Éléments jamais exécutés", find_unreachable_nodes),
    ("invalid-comparison-syntax", Severity::Error, "Syntaxe de comparaison incorrecte", find_invalid_comparisons),
    ("invalid-assignment-syntax", Severity::Error, "Syntaxe d’affectation incorrecte", find_invalid_assignments),
    ("unbounded-loop-without-exit", Severity::Error, "Boucle sans sortie", find_unbounded_without_exit),
    ("nonterminating-bounded-loop", Severity::Error, "Boucle bornée sans fin", find_nonterminating_bounded),
    ("too-many-children", Severity::Warning, "Trop de sous-éléments", find_too_many_children),
    ("plan-too-large", Severity::Warning, "Plan trop grand", find_oversized_plans),
    ("inconsistent-alternative-types", Severity::Error, "Types inconsistants", find_inconsistent_alternative_types),
    ("inconsistent-if-information", Severity::Warning, "Informations inconsistantes", find_inconsistent_if_information),
    ("switch-case-comparison", Severity::Error, "Comparaison dans un switch", find_switch_comparisons),
    ("if-prefer-switch", Severity::Warning, "Switch préférable", find_ifs_better_as_switches),
    ("dynamic-type", Severity::Warning, "Variable dynamiquement typée", find_dynamic_types),
];

pub fn rule_ids() -> Vec<&'static str> {
    RULES.iter().map(|r| r.0).collect()
}

pub fn analyze(snapshot: &Snapshot) -> Vec<Finding> {
    let indexed = index_snapshot(&snapshot.roots);
    let by_path = indexed.iter().enumerate().map(|(i, e)| (e.node.path.as_str(), i)).collect();
    let root_paths = snapshot.roots.nodes.iter().map(|n| n.path.as_str()).collect();
    let known = collect_known_symbols(snapshot);
    let mut available_before = HashMap::new();
    let root_set: HashSet<&str> = snapshot.roots.nodes.iter().map(|n| n.path.as_str()).collect();
    walk_availability(&snapshot.roots, &HashSet::new(), &root_set, &mut available_before);
    let state = State { snapshot, indexed, by_path, available_before, root_paths, known };
    let mut findings = Vec::new();
    for (_, _, _, run) in RULES {
        findings.extend(run(&state));
    }
    let order: HashMap<&str, usize> = RULES.iter().enumerate().map(|(i, r)| (r.0, i)).collect();
    findings.sort_by(|a, b| {
        order[a.rule_id]
            .cmp(&order[b.rule_id])
            .then_with(|| a.target_paths.first().cmp(&b.target_paths.first()))
    });
    findings
}

fn finding(
    rule_id: &'static str,
    target_paths: Vec<String>,
    message: String,
    explanation: &'static str,
    suggestion: &'static str,
    evidence: Option<String>,
    fix: Option<Fix>,
) -> Finding {
    let (_, severity, title, _) = RULES.iter().find(|r| r.0 == rule_id).expect("known rule");
    let mut parts = vec![rule_id.to_owned()];
    parts.extend(target_paths.iter().cloned());
    parts.push(evidence.clone().unwrap_or_default());
    Finding {
        fingerprint: parts.join("|"),
        rule_id,
        severity: *severity,
        title,
        message,
        explanation,
        evidence,
        suggestion,
        target_paths,
        fix,
    }
}

fn fix(id: FixId, label: &'static str, requires_confirmation: bool) -> Fix {
    Fix { id, label, requires_confirmation, value: None, variable: None, values: Vec::new(), plan_path: None }
}

pub fn normalize_name(v: &str) -> String {
    v.trim().to_lowercase()
}

fn has_name(names: &HashSet<String>, name: &str) -> bool {
    names.contains(&normalize_name(name))
}

fn format_list(values: &[String]) -> String {
    if values.len() <= 1 {
        return format!("« {} »", values.first().map(String::as_str).unwrap_or(""));
    }
    values.iter().map(|v| format!("« {v} »")).collect::<Vec<_>>().join(", ")
}

fn is_problem(n: &Node) -> bool {
    matches!(n.kind, NodeKind::Problem | NodeKind::Procedure)
}

fn has_incomplete_alternative(n: &Node) -> bool {
    matches!(n.kind, NodeKind::If | NodeKind::Switch) && (n.sequences.is_empty() || n.sequences.iter().any(|s| s.label.is_none()))
}

fn is_incomplete(n: &Node) -> bool {
    match n.kind {
        NodeKind::Problem | NodeKind::Procedure => n.label.is_none(),
        NodeKind::If => has_incomplete_alternative(n),
        NodeKind::Switch => n.expression.is_none() || has_incomplete_alternative(n),
        NodeKind::BoundedLoop => n.iterator.is_none() || n.lower_bound.is_none() || n.upper_bound.is_none() || n.step.is_none(),
        NodeKind::UnboundedLoop => !n.sequences.iter().any(|s| s.nodes.iter().any(|c| !is_incomplete(c))),
        NodeKind::Exit => false,
    }
}

fn index_snapshot(roots: &Sequence) -> Vec<Indexed<'_>> {
    fn visit<'a>(seq: &'a Sequence, ancestors: &[&'a Node], loops: &[&'a Node], in_alt: bool, out: &mut Vec<Indexed<'a>>) {
        for (index, node) in seq.nodes.iter().enumerate() {
            out.push(Indexed {
                node,
                sequence: seq,
                index,
                ancestors: ancestors.to_vec(),
                loops: loops.to_vec(),
                in_alternative: in_alt,
            });
            let mut next_loops = loops.to_vec();
            if matches!(node.kind, NodeKind::BoundedLoop | NodeKind::UnboundedLoop) {
                next_loops.push(node);
            }
            let is_alt = matches!(node.kind, NodeKind::If | NodeKind::Switch);
            let mut next_anc = ancestors.to_vec();
            next_anc.push(node);
            for child in &node.sequences {
                visit(child, &next_anc, &next_loops, in_alt || is_alt, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(roots, &[], &[], false, &mut out);
    out
}

fn walk_availability(
    seq: &Sequence,
    incoming: &HashSet<String>,
    roots: &HashSet<&str>,
    before: &mut HashMap<String, HashSet<String>>,
) -> HashSet<String> {
    let mut available = incoming.clone();
    for node in &seq.nodes {
        before.insert(node.path.clone(), available.clone());
        let mut child_in = available.clone();
        for i in &node.inputs {
            child_in.insert(normalize_name(i));
        }
        if let Some(it) = &node.iterator {
            child_in.insert(normalize_name(it));
        }
        let branch_results: Vec<HashSet<String>> =
            node.sequences.iter().map(|c| walk_availability(c, &child_in, roots, before)).collect();
        if matches!(node.kind, NodeKind::If | NodeKind::Switch)
            && let Some(first) = branch_results.first()
        {
            let mut common = first.clone();
            for r in &branch_results[1..] {
                common.retain(|n| r.contains(n));
            }
            available.extend(common);
        }
        if is_problem(node) {
            for o in &node.outputs {
                available.insert(normalize_name(o));
            }
            let a = parse_assignment(node.label.as_deref().unwrap_or(""), &[]);
            if a.valid
                && let Some(lhs) = &a.lhs
            {
                available.insert(normalize_name(lhs));
            }
        }
        if roots.contains(node.path.as_str()) {
            for i in &node.inputs {
                available.insert(normalize_name(i));
            }
        }
    }
    available
}

fn collect_known_symbols(snapshot: &Snapshot) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push = |s: String, out: &mut Vec<String>| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    for (k, _) in &snapshot.dictionary {
        let k = k.trim();
        if !k.is_empty() {
            push(k.to_owned(), &mut out);
        }
    }
    for e in index_snapshot(&snapshot.roots) {
        for name in e.node.inputs.iter().chain(&e.node.outputs) {
            if !name.trim().is_empty() {
                push(name.trim().to_owned(), &mut out);
            }
        }
        if let Some(it) = &e.node.iterator
            && !it.trim().is_empty()
        {
            push(it.trim().to_owned(), &mut out);
        }
        if let Some(lhs) = parse_assignment(e.node.label.as_deref().unwrap_or(""), &[]).lhs {
            push(lhs, &mut out);
        }
    }
    out
}

fn collect_refs(node: &Node, known: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    for n in collect_direct_reads(node, known).1 {
        out.insert(normalize_name(&n));
    }
    if is_problem(node) {
        let label = node.label.as_deref().unwrap_or("");
        if !parse_assignment(label, known).is_assignment {
            for n in extract_identifiers(label, known) {
                out.insert(normalize_name(&n));
            }
        }
        for o in &node.outputs {
            out.insert(normalize_name(o));
        }
    }
    for seq in &node.sequences {
        if let Some(l) = &seq.label {
            for n in extract_identifiers(l, known) {
                out.insert(normalize_name(&n));
            }
        }
        for c in &seq.nodes {
            out.extend(collect_refs(c, known));
        }
    }
    out
}

fn collect_later_refs(e: &Indexed, known: &[String]) -> HashSet<String> {
    let mut out = HashSet::new();
    for n in &e.sequence.nodes[e.index + 1..] {
        for i in &n.inputs {
            out.insert(normalize_name(i));
        }
        out.extend(collect_refs(n, known));
    }
    out
}

static LOGICAL_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(?:ET|OU)(?-u:\b)|&&|\|\|").unwrap());
static LEADING_NON: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*NON(?-u:\b)").unwrap());
static SINGLE_IDENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\p{L}_][\p{L}\p{N}_]*$").unwrap());
static ARITH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[+\-*/%\[\]]").unwrap());

fn collect_direct_reads(node: &Node, known: &[String]) -> (bool, Vec<String>) {
    match node.kind {
        NodeKind::Problem | NodeKind::Procedure => {
            let a = parse_assignment(node.label.as_deref().unwrap_or(""), known);
            if a.is_assignment { (a.valid, a.identifiers) } else { (true, Vec::new()) }
        }
        NodeKind::Switch => (true, expression_reads(node.expression.as_deref().unwrap_or(""), known)),
        NodeKind::BoundedLoop => (
            true,
            extract_identifiers(
                &format!(
                    "{} {} {}",
                    node.lower_bound.as_deref().unwrap_or(""),
                    node.upper_bound.as_deref().unwrap_or(""),
                    node.step.as_deref().unwrap_or("")
                ),
                known,
            ),
        ),
        NodeKind::If => {
            let parsed: Vec<ParsedCondition> =
                node.sequences.iter().map(|s| parse_condition(s.label.as_deref().unwrap_or(""), known)).collect();
            let valid = parsed.iter().all(|p| p.valid || p.is_else);
            let ids = parsed
                .iter()
                .enumerate()
                .flat_map(|(i, p)| condition_reads(node.sequences[i].label.as_deref().unwrap_or(""), p, known))
                .collect();
            (valid, ids)
        }
        _ => (true, Vec::new()),
    }
}

fn push_unique(v: &mut Vec<String>, s: String) {
    if !v.contains(&s) {
        v.push(s);
    }
}

fn condition_reads(label: &str, parsed: &ParsedCondition, known: &[String]) -> Vec<String> {
    if parsed.is_else {
        return Vec::new();
    }
    let mut out = Vec::new();
    for n in parsed.identifiers.iter().filter(|n| is_known(n, known)) {
        push_unique(&mut out, n.clone());
    }
    if !parsed.comparisons.is_empty() {
        for c in &parsed.comparisons {
            for operand in [&c.left, &c.right] {
                for n in expression_reads(operand, known) {
                    push_unique(&mut out, n);
                }
            }
        }
        return out;
    }
    for operand in LOGICAL_SPLIT.split(label) {
        let normalized = LEADING_NON.replace(operand, "").replace(['(', ')'], "");
        for n in expression_reads(normalized.trim(), known) {
            push_unique(&mut out, n);
        }
    }
    out
}

fn expression_reads(expression: &str, known: &[String]) -> Vec<String> {
    let ids = extract_identifiers(expression, known);
    let mut out: Vec<String> = Vec::new();
    for n in ids.iter().filter(|n| is_known(n, known)) {
        push_unique(&mut out, n.clone());
    }
    let text = expression.trim();
    if SINGLE_IDENT.is_match(text) || ARITH.is_match(text) {
        for n in ids {
            push_unique(&mut out, n);
        }
    }
    out
}

fn is_known(name: &str, known: &[String]) -> bool {
    known.iter().any(|s| normalize_name(s) == normalize_name(name))
}

fn all_sequences(root: &Sequence) -> Vec<&Sequence> {
    let mut out = vec![root];
    for n in &root.nodes {
        for s in &n.sequences {
            out.extend(all_sequences(s));
        }
    }
    out
}

fn dictionary_type<'a>(snapshot: &'a Snapshot, name: &str) -> Option<&'a str> {
    snapshot
        .dictionary
        .iter()
        .find(|(k, _)| normalize_name(k) == normalize_name(name))
        .and_then(|(_, v)| v.as_deref())
}

fn parse_strict_number(v: Option<&str>) -> Option<f64> {
    let v = v?.trim();
    if !NUMBER.is_match(v) {
        return None;
    }
    v.replacen(',', ".", 1).parse::<f64>().ok().filter(|f| f.is_finite())
}

// ---- rules ---------------------------------------------------------------------

fn find_magic_inputs(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in &s.indexed {
        let node = e.node;
        if !is_problem(node) || is_incomplete(node) || s.root_paths.contains(node.path.as_str()) {
            continue;
        }
        let empty = HashSet::new();
        let available = s.available_before.get(&node.path).unwrap_or(&empty);
        let missing: Vec<String> = node.inputs.iter().filter(|n| !has_name(available, n)).cloned().collect();
        if missing.is_empty() {
            continue;
        }
        out.push(finding(
            "magic-input",
            vec![node.path.clone()],
            format!("La donnée {} ne provient d’aucun élément précédent.", format_list(&missing)),
            "Une donnée d’un sous-problème doit être fournie par son contexte ou par un résultat calculé auparavant.",
            "Reliez la donnée à un résultat antérieur ou corrigez l’interface du sous-problème.",
            Some(missing.join(", ")),
            None,
        ));
    }
    out
}

fn find_unused_inputs(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in &s.indexed {
        let node = e.node;
        if !is_problem(node) || is_incomplete(node) || node.inputs.is_empty() {
            continue;
        }
        let refs = collect_refs(node, &s.known);
        let unused: Vec<String> = node.inputs.iter().filter(|n| !has_name(&refs, n)).cloned().collect();
        if unused.is_empty() {
            continue;
        }
        out.push(finding(
            "unused-input",
            vec![node.path.clone()],
            format!("La donnée {} n’est jamais utilisée.", format_list(&unused)),
            "L’interface déclare une donnée qui n’est lue ni par ce problème ni par sa décomposition.",
            "Utilisez cette donnée ou retirez-la de l’interface.",
            Some(unused.join(", ")),
            None,
        ));
    }
    out
}

fn find_unused_outputs(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in &s.indexed {
        let node = e.node;
        if !is_problem(node) || is_incomplete(node) || s.root_paths.contains(node.path.as_str()) || node.outputs.is_empty() {
            continue;
        }
        let mut later = collect_later_refs(e, &s.known);
        for a in &e.ancestors {
            for o in &a.outputs {
                later.insert(normalize_name(o));
            }
        }
        let unused: Vec<String> = node.outputs.iter().filter(|n| !has_name(&later, n)).cloned().collect();
        if unused.is_empty() {
            continue;
        }
        out.push(finding(
            "unused-output",
            vec![node.path.clone()],
            format!("Le résultat {} n’est jamais réutilisé.", format_list(&unused)),
            "Un résultat intermédiaire doit alimenter une étape suivante ou être propagé par l’interface parente.",
            "Réutilisez ce résultat, propagez-le, ou retirez-le de l’interface.",
            Some(unused.join(", ")),
            None,
        ));
    }
    out
}

fn find_magic_variables(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in &s.indexed {
        let node = e.node;
        if is_incomplete(node) {
            continue;
        }
        let (valid, reads) = collect_direct_reads(node, &s.known);
        if !valid {
            continue;
        }
        let mut available = s.available_before.get(&node.path).cloned().unwrap_or_default();
        for i in &node.inputs {
            available.insert(normalize_name(i));
        }
        let lhs = if is_problem(node) {
            parse_assignment(node.label.as_deref().unwrap_or(""), &s.known).lhs.unwrap_or_default()
        } else {
            String::new()
        };
        let missing: Vec<String> = reads
            .into_iter()
            .filter(|n| !has_name(&available, n) && normalize_name(n) != normalize_name(&lhs))
            .collect();
        if missing.is_empty() {
            continue;
        }
        out.push(finding(
            "magic-variable",
            vec![node.path.clone()],
            format!("La variable {} est lue avant d’être définie.", format_list(&missing)),
            "Le dictionnaire peut documenter une variable, mais une valeur doit être introduite dans le flux de l’algorithme.",
            "Ajoutez une donnée d’entrée, un calcul antérieur ou corrigez le nom utilisé.",
            Some(missing.join(", ")),
            None,
        ));
    }
    out
}

fn find_exits_outside_loops(s: &State) -> Vec<Finding> {
    s.indexed
        .iter()
        .filter(|e| {
            e.node.kind == NodeKind::Exit
                && (e.loops.is_empty() || e.loops.last().map(|l| l.kind) != Some(NodeKind::UnboundedLoop) || !e.in_alternative)
        })
        .map(|e| {
            finding(
                "exit-outside-loop",
                vec![e.node.path.clone()],
                "Cet arrêt n’appartient pas à une branche d’une boucle non bornée.".into(),
                "Une condition de sortie n’a de sens que dans une alternative contrôlant une boucle non bornée.",
                "Déplacez l’arrêt dans une condition de la boucle concernée.",
                None,
                None,
            )
        })
        .collect()
}

fn find_exits_in_bounded_loops(s: &State) -> Vec<Finding> {
    s.indexed
        .iter()
        .filter(|e| e.node.kind == NodeKind::Exit && e.loops.last().map(|l| l.kind) == Some(NodeKind::BoundedLoop))
        .map(|e| {
            finding(
                "exit-in-bounded-loop",
                vec![e.node.path.clone()],
                "Cet arrêt se trouve dans une boucle déjà bornée.".into(),
                "Les bornes déterminent déjà la terminaison de cette boucle.",
                "Retirez l’arrêt ou utilisez une boucle non bornée si la sortie est conditionnelle.",
                None,
                None,
            )
        })
        .collect()
}

fn find_unreachable_nodes(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for seq in all_sequences(&s.snapshot.roots) {
        let Some(exit) = seq.nodes.iter().position(|n| n.kind == NodeKind::Exit) else { continue };
        if exit == seq.nodes.len() - 1 {
            continue;
        }
        let targets: Vec<String> = seq.nodes[exit + 1..].iter().filter(|n| !is_incomplete(n)).map(|n| n.path.clone()).collect();
        if targets.is_empty() {
            continue;
        }
        out.push(finding(
            "unreachable-after-exit",
            targets,
            "Ces éléments ne seront jamais exécutés après l’arrêt.".into(),
            "L’exécution de la branche se termine dès que la condition de sortie est atteinte.",
            "Déplacez ces éléments avant l’arrêt ou dans une autre branche.",
            None,
            None,
        ));
    }
    out
}

fn alternatives<'a>(s: &'a State, kinds: &'a [NodeKind]) -> impl Iterator<Item = &'a Node> + 'a {
    s.indexed.iter().map(|e| e.node).filter(move |n| kinds.contains(&n.kind))
}

fn find_invalid_comparisons(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::If, NodeKind::Switch]) {
        if has_incomplete_alternative(node) {
            continue;
        }
        for seq in &node.sequences {
            let p = parse_condition(seq.label.as_deref().unwrap_or(""), &s.known);
            if p.is_else || p.valid {
                continue;
            }
            let f = p.uses_double_equals.then(|| fix(FixId::NormalizeComparison, "Remplacer == par =", false));
            out.push(finding(
                "invalid-comparison-syntax",
                vec![seq.path.clone()],
                "Cette condition n’utilise pas une syntaxe de comparaison valide.".into(),
                "AlgoForge utilise = pour comparer et ET, OU ou NON pour combiner les expressions.",
                "Corrigez la condition.",
                seq.label.clone(),
                f,
            ));
        }
    }
    out
}

fn find_invalid_assignments(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in &s.indexed {
        let node = e.node;
        if !is_problem(node) || is_incomplete(node) {
            continue;
        }
        let p = parse_assignment(node.label.as_deref().unwrap_or(""), &s.known);
        if !p.is_assignment || p.valid {
            continue;
        }
        let fixable = matches!(p.operator.as_deref(), Some("=") | Some("->"));
        out.push(finding(
            "invalid-assignment-syntax",
            vec![node.path.clone()],
            "Cette affectation doit utiliser la flèche ←.".into(),
            "Le symbole = est réservé aux comparaisons dans le formalisme AlgoForge.",
            "Remplacez l’opérateur par ←.",
            node.label.clone(),
            fixable.then(|| fix(FixId::NormalizeAssignment, "Utiliser ←", false)),
        ));
    }
    out
}

fn find_unbounded_without_exit(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for e in s.indexed.iter().filter(|e| e.node.kind == NodeKind::UnboundedLoop) {
        if is_incomplete(e.node) {
            continue;
        }
        let has_exit = s.indexed.iter().any(|c| {
            c.node.kind == NodeKind::Exit && c.loops.last().map(|l| l.path.as_str()) == Some(e.node.path.as_str()) && c.in_alternative
        });
        if has_exit {
            continue;
        }
        out.push(finding(
            "unbounded-loop-without-exit",
            vec![e.node.path.clone()],
            "Cette boucle non bornée ne contient aucune condition de sortie.".into(),
            "Sans arrêt accessible, la boucle ne peut pas se terminer.",
            "Ajoutez une alternative contenant une condition de sortie.",
            None,
            None,
        ));
    }
    out
}

fn find_nonterminating_bounded(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::BoundedLoop]) {
        let (Some(lower), Some(upper), Some(step)) = (
            parse_strict_number(node.lower_bound.as_deref()),
            parse_strict_number(node.upper_bound.as_deref()),
            parse_strict_number(node.step.as_deref()),
        ) else {
            continue;
        };
        let terminates = step.abs() > 0.0
            && (lower == upper || if upper > lower { node.increasing != Some(false) } else { node.increasing == Some(false) });
        if terminates {
            continue;
        }
        out.push(finding(
            "nonterminating-bounded-loop",
            vec![node.path.clone()],
            "Les bornes, le sens et le pas de cette boucle ne permettent pas d’atteindre la fin.".into(),
            "Un pas nul ou un déplacement opposé à la borne terminale rend la boucle infinie.",
            "Corrigez le pas, le sens ou les bornes de l’itération.",
            Some(format!(
                "{} → {}, pas {}",
                node.lower_bound.as_deref().unwrap_or(""),
                node.upper_bound.as_deref().unwrap_or(""),
                node.step.as_deref().unwrap_or("")
            )),
            None,
        ));
    }
    out
}

fn find_too_many_children(s: &State) -> Vec<Finding> {
    all_sequences(&s.snapshot.roots)
        .into_iter()
        .map(|seq| seq.nodes.iter().filter(|n| !is_incomplete(n)).collect::<Vec<_>>())
        .filter(|nodes| nodes.len() > 7)
        .map(|nodes| {
            finding(
                "too-many-children",
                nodes.iter().map(|n| n.path.clone()).collect(),
                format!("Cette décomposition contient {} sous-éléments directs.", nodes.len()),
                "Au-delà de sept étapes, la décomposition devient difficile à lire.",
                "Regroupez les étapes dans des sous-problèmes intermédiaires.",
                Some(nodes.len().to_string()),
                None,
            )
        })
        .collect()
}

fn find_oversized_plans(s: &State) -> Vec<Finding> {
    s.snapshot
        .layouts
        .iter()
        .filter(|l| {
            !l.target_paths.iter().any(|p| s.by_path.get(p.as_str()).is_some_and(|i| is_incomplete(s.indexed[*i].node)))
        })
        .filter(|l| l.width > l.viewport_width || l.height > l.viewport_height)
        .map(|l| {
            let mut f = fix(FixId::PrettifyPlan, "Réorganiser le plan", true);
            f.plan_path = Some(l.path.clone());
            finding(
                "plan-too-large",
                l.target_paths.clone(),
                "Ce plan dépasse l’espace visible à 100 %.".into(),
                "Une disposition très étendue rend la lecture et l’export moins prévisibles.",
                "Réorganisez automatiquement le plan ou rapprochez les éléments.",
                Some(format!("{:.1} × {:.1}", l.width, l.height)),
                Some(f),
            )
        })
        .collect()
}

fn find_inconsistent_alternative_types(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::If, NodeKind::Switch]) {
        if has_incomplete_alternative(node) {
            continue;
        }
        let discriminant = (node.kind == NodeKind::Switch).then(|| node.expression.clone().unwrap_or_default().trim().to_owned());
        // (type, path, value, variable)
        let mut observed: Vec<(InferredType, String, String, Option<String>)> = Vec::new();
        for seq in &node.sequences {
            let p = parse_condition(seq.label.as_deref().unwrap_or(""), &s.known);
            if !p.valid || p.is_else {
                continue;
            }
            if node.kind == NodeKind::Switch {
                observed.push((
                    infer_literal_type(seq.label.as_deref()),
                    seq.path.clone(),
                    seq.label.clone().unwrap_or_default(),
                    discriminant.clone(),
                ));
            } else {
                for c in &p.comparisons {
                    observed.push((c.right_type, seq.path.clone(), c.right.clone(), Some(c.left.trim().to_owned())));
                }
            }
        }
        let mut groups: Vec<(String, Vec<&(InferredType, String, String, Option<String>)>)> = Vec::new();
        for item in &observed {
            let key = normalize_name(item.3.as_deref().unwrap_or(""));
            if key.is_empty() {
                continue;
            }
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(item),
                None => groups.push((key, vec![item])),
            }
        }
        for (variable, items) in groups {
            let known: Vec<_> = items.iter().filter(|i| i.0 != InferredType::Unknown).collect();
            let declared = dictionary_type_to_inferred(dictionary_type(s.snapshot, &variable));
            let first = known.first().map_or(InferredType::Unknown, |i| i.0);
            let inconsistent = known.iter().any(|i| !types_compatible(i.0, first) || !types_compatible(i.0, declared));
            if !inconsistent {
                continue;
            }
            out.push(finding(
                "inconsistent-alternative-types",
                items.iter().map(|i| i.1.clone()).collect(),
                format!("Les valeurs comparées à {variable} n’ont pas des types compatibles."),
                "Toutes les alternatives portant sur une même information doivent employer des valeurs compatibles.",
                "Corrigez les valeurs ou le type déclaré dans le dictionnaire.",
                Some(items.iter().map(|i| format!("{} ({})", i.2, i.0.as_str())).collect::<Vec<_>>().join(", ")),
                None,
            ));
        }
    }
    out
}

fn condition_information(p: &ParsedCondition) -> HashSet<String> {
    p.identifiers
        .iter()
        .cloned()
        .chain(p.comparisons.iter().map(|c| c.left.trim().to_owned()).filter(|s| !s.is_empty()))
        .map(|n| normalize_name(&n))
        .collect()
}

fn find_inconsistent_if_information(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::If]) {
        if has_incomplete_alternative(node) {
            continue;
        }
        let branches: Vec<(&Sequence, ParsedCondition)> = node
            .sequences
            .iter()
            .map(|seq| (seq, parse_condition(seq.label.as_deref().unwrap_or(""), &s.known)))
            .filter(|(_, p)| p.valid && !p.is_else)
            .collect();
        if branches.len() < 2 {
            continue;
        }
        let mut common = condition_information(&branches[0].1);
        for (_, p) in &branches[1..] {
            let ids = condition_information(p);
            common.retain(|i| ids.contains(i));
        }
        if !common.is_empty() {
            continue;
        }
        out.push(finding(
            "inconsistent-if-information",
            branches.iter().map(|(seq, _)| seq.path.clone()).collect(),
            "Les branches de cette structure ne testent aucune information commune.".into(),
            "Une chaîne SI/SINON SI est généralement destinée à discriminer un même état.",
            "Séparez les tests indépendants ou reformulez les conditions.",
            None,
            None,
        ));
    }
    out
}

static HAS_LOGICAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(?:ET|OU)(?-u:\b)|&&|\|\|").unwrap());

fn find_switch_comparisons(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::Switch]) {
        if has_incomplete_alternative(node) {
            continue;
        }
        let mut values: HashSet<String> = HashSet::new();
        for seq in &node.sequences {
            let label = seq.label.as_deref().unwrap_or("");
            let p = parse_condition(label, &s.known);
            if p.is_else || !p.valid {
                continue;
            }
            let has_comparison = !p.comparisons.is_empty() || HAS_LOGICAL.is_match(label);
            if !has_comparison {
                values.insert(normalize_name(label));
                continue;
            }
            let simple = p.comparisons.len() == 1
                && p.comparisons[0].operator == "="
                && normalize_name(&p.comparisons[0].left) == normalize_name(node.expression.as_deref().unwrap_or(""))
                && !values.contains(&normalize_name(&p.comparisons[0].right));
            let f = simple.then(|| {
                let mut f = fix(FixId::NormalizeSwitchCase, "Conserver la valeur du cas", false);
                f.value = Some(p.comparisons[0].right.clone());
                f
            });
            out.push(finding(
                "switch-case-comparison",
                vec![seq.path.clone()],
                "Un cas de switch doit contenir une valeur, pas une comparaison.".into(),
                "L’expression à tester est déjà portée par le switch.",
                "Conservez uniquement la valeur du cas.",
                seq.label.clone(),
                f,
            ));
        }
    }
    out
}

fn find_ifs_better_as_switches(s: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for node in alternatives(s, &[NodeKind::If]) {
        if has_incomplete_alternative(node) {
            continue;
        }
        let candidates: Vec<ParsedCondition> =
            node.sequences.iter().map(|seq| parse_condition(seq.label.as_deref().unwrap_or(""), &s.known)).collect();
        let non_else: Vec<&ParsedCondition> = candidates.iter().filter(|p| !p.is_else).collect();
        if non_else.len() < 3 || candidates.iter().any(|p| !p.valid) {
            continue;
        }
        let comparisons: Vec<Option<&ParsedComparison>> = non_else.iter().map(|p| p.comparisons.first()).collect();
        if comparisons.iter().enumerate().any(|(i, c)| match c {
            None => true,
            Some(c) => c.operator != "=" || non_else[i].comparisons.len() != 1 || c.right_type == InferredType::Unknown,
        }) {
            continue;
        }
        let comparisons: Vec<&ParsedComparison> = comparisons.into_iter().flatten().collect();
        let variable = comparisons[0].left.trim().to_owned();
        let values: Vec<String> = comparisons.iter().map(|c| c.right.trim().to_owned()).collect();
        let distinct: HashSet<String> = values.iter().map(|v| normalize_name(v)).collect();
        if variable.is_empty()
            || comparisons.iter().any(|c| normalize_name(&c.left) != normalize_name(&variable))
            || distinct.len() != values.len()
        {
            continue;
        }
        let mut f = fix(FixId::ConvertIfToSwitch, "Transformer en switch", true);
        f.variable = Some(variable.clone());
        f.values = values.clone();
        out.push(finding(
            "if-prefer-switch",
            vec![node.path.clone()],
            "Cette structure SI serait plus lisible sous forme de switch.".into(),
            "Au moins trois branches comparent la même expression à des valeurs distinctes.",
            "Transformez la structure en switch.",
            Some(format!("{variable}: {}", values.join(", "))),
            Some(f),
        ));
    }
    out
}

fn find_dynamic_types(s: &State) -> Vec<Finding> {
    let mut assignments: Vec<(String, Vec<(String, InferredType, String)>)> = Vec::new();
    for e in s.indexed.iter().filter(|e| is_problem(e.node)) {
        if is_incomplete(e.node) {
            continue;
        }
        let p = parse_assignment(e.node.label.as_deref().unwrap_or(""), &s.known);
        let Some(lhs) = p.lhs.as_ref().filter(|l| !l.is_empty()) else { continue };
        if !p.is_assignment || !p.valid || p.inferred_type == InferredType::Unknown {
            continue;
        }
        let key = normalize_name(lhs);
        let item = (e.node.path.clone(), p.inferred_type, p.rhs.clone().unwrap_or_default());
        match assignments.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(item),
            None => assignments.push((key, vec![item])),
        }
    }
    let mut out = Vec::new();
    for (variable, values) in assignments {
        let declared = dictionary_type_to_inferred(dictionary_type(s.snapshot, &variable));
        let first = values[0].1;
        if !values.iter().any(|v| !types_compatible(v.1, first) || !types_compatible(v.1, declared)) {
            continue;
        }
        out.push(finding(
            "dynamic-type",
            values.iter().map(|v| v.0.clone()).collect(),
            format!("La variable {variable} reçoit des valeurs de types incompatibles."),
            "Une information doit conserver un type compatible pendant toute la conception.",
            "Corrigez les affectations ou le type indiqué dans le dictionnaire.",
            Some(values.iter().map(|v| format!("{} ({})", v.2, v.1.as_str())).collect::<Vec<_>>().join(", ")),
            None,
        ));
    }
    out
}
