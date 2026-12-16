//! `.af` (de)serialization.
//!
//! Loading follows `PlanTravail.chargerDepuisJSON` and exporting follows the elements'
//! `toJSON` / `toJSONspecifier` methods, so files written here open in the web editor
//! and vice versa. Envelope handling mirrors `src/common/algorithmFormat.ts`.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::document::*;

pub const CURRENT_VERSION: u64 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct FormatError(pub String);

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FormatError {}

/// `decodeAlgoForgeDocument`: legacy root array (v0) or `{version: 1, algorithm}`.
pub fn decode_document(value: Value) -> Result<(u64, Vec<Value>), FormatError> {
    match value {
        Value::Array(items) => Ok((0, items)),
        Value::Object(mut obj) => {
            let version = obj.get("version").and_then(|v| {
                if v.is_u64() {
                    v.as_u64()
                } else if let Some(f) = v.as_f64() {
                    (f.fract() == 0.0 && f >= 0.0).then_some(f as u64)
                } else {
                    None
                }
            });
            let Some(version) = version else {
                return Err(FormatError(
                    "Versioned AlgoForge documents must declare a non-negative integer version.".into(),
                ));
            };
            if version > CURRENT_VERSION {
                return Err(FormatError(format!(
                    "This document uses AlgoForge format version {version}. AlgoForge format version {CURRENT_VERSION} is the newest version supported here; a newer AlgoForge version is required."
                )));
            }
            if version != CURRENT_VERSION {
                return Err(FormatError(
                    "AlgoForge format version 0 is represented by a legacy root JSON array, not a versioned object.".into(),
                ));
            }
            match obj.remove("algorithm") {
                Some(Value::Array(items)) => Ok((version, items)),
                _ => Err(FormatError("AlgoForge format version 1 requires an \"algorithm\" array.".into())),
            }
        }
        _ => Err(FormatError(
            "AlgoForge documents must contain a legacy JSON array or a versioned document object.".into(),
        )),
    }
}

/// Parse file text (`interpreterFichierAlgorithme` without Tabula Rasa): accepts a
/// JSON document or a JSON string containing one.
pub fn parse_document_text(text: &str) -> Result<Vec<Value>, FormatError> {
    let mut value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| FormatError("Le fichier n'est pas au format JSON.".into()))?;
    if let Value::String(inner) = &value {
        value = serde_json::from_str(inner).map_err(|_| FormatError("Le fichier n'est pas au format JSON.".into()))?;
    }
    decode_document(value).map(|(_, items)| items)
}

/// `serializeAlgoForgeDocument`: pretty JSON (2 spaces) with a trailing newline.
pub fn serialize_document(algorithm: Vec<Value>) -> String {
    let doc = json!({ "version": CURRENT_VERSION, "algorithm": algorithm });
    let mut out = serde_json::to_string_pretty(&doc).expect("serializable");
    out.push('\n');
    out
}

// ---------------------------------------------------------------------------------
// Loading

fn str_field<'a>(obj: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

/// Text of a JSON value the way JS string concatenation would render it.
fn js_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Number(n) => n.as_f64().map(js_number).unwrap_or_default(),
        Value::Bool(b) => b.to_string(),
        Value::Object(o) => o
            .get("nom")
            .or_else(|| o.get("_nom"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| "[object Object]".into()),
        Value::Array(_) => String::new(),
    }
}

fn coord(obj: &Map<String, Value>, key: &str) -> f64 {
    match obj.get(key) {
        Some(Value::String(s)) => parse_float(s).unwrap_or(0.0),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// `Probleme.afficher`: join entries with "," but only once something was written.
fn join_information(list: Option<&Value>) -> String {
    let mut acc = String::new();
    if let Some(Value::Array(items)) = list {
        for item in items {
            if !acc.is_empty() {
                acc.push(',');
            }
            acc.push_str(&js_text(item));
        }
    }
    acc
}

fn array<'a>(obj: &'a Map<String, Value>, key: &str) -> &'a [Value] {
    obj.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

impl Document {
    /// `PlanTravail.chargerDepuisJSON`: create the elements of `items` in `plan` and
    /// return the top-level ones. A `DictionnaireDonnee` entry replaces the
    /// dictionary when `load_dictionary` is set.
    pub fn load_json(&mut self, plan: PlanId, items: &[Value], load_dictionary: bool) -> Vec<NodeId> {
        let mut created = Vec::new();
        for item in items {
            let Some(obj) = item.as_object() else { continue };
            match str_field(obj, "typeElement") {
                Some(t @ ("Probleme" | "Procedure")) => {
                    let procedure = t == "Procedure";
                    let mut problem = Problem::new(procedure);
                    if let Some(label) = obj.get("libelle").filter(|v| !v.is_null()) {
                        problem.label = js_text(label);
                    }
                    problem.inputs = join_information(obj.get("listeDonnes"));
                    problem.outputs = join_information(obj.get("listeResultats"));
                    let id = self.add_node(plan, coord(obj, "abscisse"), coord(obj, "ordonnee"), Kind::Problem(problem));
                    for child in self.load_json(plan, array(obj, "enfants"), false) {
                        self.link(ParentRef::new(id, 0), child);
                    }
                    if !procedure && obj.get("estDecomposeAilleurs").is_some_and(truthy) {
                        self.decompose_elsewhere(id);
                    }
                    created.push(id);
                }
                Some(t @ ("StructureSi" | "StructureSwitch")) => {
                    let switch_expression = (t == "StructureSwitch").then(|| {
                        obj.get("expressionATester").filter(|v| !v.is_null()).map(js_text).unwrap_or_default()
                    });
                    let raw_conditions: Vec<&Map<String, Value>> = array(obj, "conditions")
                        .iter()
                        .filter_map(Value::as_object)
                        .filter(|c| str_field(c, "typeElement") == Some("Condition"))
                        .collect();
                    let mut conditions: Vec<Condition> = raw_conditions
                        .iter()
                        .map(|c| Condition {
                            label: c.get("libelle").filter(|v| !v.is_null()).map(js_text).unwrap_or_default(),
                            children: Vec::new(),
                        })
                        .collect();
                    if conditions.is_empty() {
                        conditions.push(Condition::default());
                    }
                    let id = self.add_node(
                        plan,
                        coord(obj, "abscisse"),
                        coord(obj, "ordonnee"),
                        Kind::Alternative(Alternative { switch_expression, conditions }),
                    );
                    for (branch, cond) in raw_conditions.iter().enumerate() {
                        for child in self.load_json(plan, array(cond, "enfants"), false) {
                            self.link(ParentRef::new(id, branch), child);
                        }
                    }
                    created.push(id);
                }
                Some(t @ ("StructureIterativeNonBornee" | "StructureIterativeBornee")) => {
                    let bounds = (t == "StructureIterativeBornee").then(|| {
                        let d = LoopBounds::default();
                        let text = |k: &str, def: String| obj.get(k).filter(|v| !v.is_null()).map(js_text).unwrap_or(def);
                        LoopBounds {
                            variable: text("variableAIterer", d.variable),
                            lower: text("borneInferieure", d.lower),
                            upper: text("borneSuperieure", d.upper),
                            step: text("pas", d.step),
                            increasing: obj.get("croissant").map(truthy).unwrap_or(true),
                        }
                    });
                    let id = self.add_node(
                        plan,
                        coord(obj, "abscisse"),
                        coord(obj, "ordonnee"),
                        Kind::Loop(Loop { bounds, children: Vec::new() }),
                    );
                    for child in self.load_json(plan, array(obj, "enfants"), false) {
                        self.link(ParentRef::new(id, 0), child);
                    }
                    created.push(id);
                }
                Some("ConditionSortie") => {
                    created.push(self.add_node(plan, coord(obj, "abscisse"), coord(obj, "ordonnee"), Kind::Exit));
                }
                Some("DictionnaireDonnee") if load_dictionary => {
                    self.dictionary = DictionaryData {
                        types: obj.get("types").and_then(Value::as_object).cloned(),
                        meanings: obj.get("signification").and_then(Value::as_object).cloned(),
                    };
                }
                _ => {}
            }
        }
        created
    }

    /// Build a whole document from an algorithm array.
    pub fn from_json(items: &[Value]) -> Document {
        let mut doc = Document::new();
        doc.load_json(MAIN_PLAN, items, true);
        doc
    }

    /// `Probleme.decomposerAutrePlan`: move the problem's subtree to a new sub-plan
    /// headed by a copy of the problem. Returns the sub-plan.
    pub fn decompose_elsewhere(&mut self, problem: NodeId) -> Option<PlanId> {
        let p = self.problem(problem)?;
        if p.subplan.is_some() || p.procedure {
            return p.subplan;
        }
        let (px, py) = {
            let n = self.node(problem)?;
            (n.x, n.y)
        };
        let mut json = self.node_to_json(problem);
        shift_tree(&mut json, -px, -py);
        let plan = self.add_plan(Some(problem));
        self.load_json(plan, &[json], false);
        self.move_plan(plan, 35.0, 2.0);
        for d in self.descendants(problem) {
            self.delete(d);
        }
        self.problem_mut(problem)?.subplan = Some(plan);
        Some(plan)
    }

    /// "Décomposer ici": bring the sub-plan's first root's children back under the
    /// problem in its own plan, then drop the sub-plan.
    pub fn decompose_here(&mut self, problem: NodeId) -> Vec<NodeId> {
        let Some(sub) = self.problem(problem).and_then(|p| p.subplan) else { return Vec::new() };
        let (px, py, plan) = {
            let n = self.node(problem).unwrap();
            (n.x, n.y, n.plan)
        };
        let first_root = self.roots(sub).first().copied();
        let mut children_json = Vec::new();
        if let Some(root) = first_root {
            let root_json = self.node_to_json(root);
            let (rx, ry) = {
                let n = self.node(root).unwrap();
                (n.x, n.y)
            };
            if let Some(Value::Array(children)) = root_json.get("enfants") {
                children_json = children.clone();
                for c in &mut children_json {
                    shift_tree(c, px - rx, py - ry);
                }
            }
        }
        self.remove_plan(sub);
        if let Some(p) = self.problem_mut(problem) {
            p.subplan = None;
        }
        let created = self.load_json(plan, &children_json, false);
        for c in &created {
            self.link(ParentRef::new(problem, 0), *c);
        }
        created
    }

    // -----------------------------------------------------------------------------
    // Exporting

    /// `exporterEnJSON` of a plan: roots in order, then the dictionary.
    pub fn export_plan(&self, plan: PlanId) -> Vec<Value> {
        let mut out: Vec<Value> = self.roots(plan).into_iter().map(|id| self.node_to_json(id)).collect();
        out.push(self.dictionary_json());
        out
    }

    /// The whole document (main plan) as the `algorithm` array.
    pub fn to_json(&self) -> Vec<Value> {
        self.export_plan(MAIN_PLAN)
    }

    pub fn dictionary_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("typeElement".into(), "DictionnaireDonnee".into());
        if let Some(t) = &self.dictionary.types {
            obj.insert("types".into(), Value::Object(t.clone()));
        }
        if let Some(s) = &self.dictionary.meanings {
            obj.insert("signification".into(), Value::Object(s.clone()));
        }
        Value::Object(obj)
    }

    /// `toJSON` of one element (with its subtree).
    pub fn node_to_json(&self, id: NodeId) -> Value {
        self.node_json(id, None)
    }

    /// `toJSONspecifier`: like `toJSON` but only keeps descendants in `keep`.
    pub fn node_to_json_filtered(&self, id: NodeId, keep: &HashSet<NodeId>) -> Value {
        self.node_json(id, Some(keep))
    }

    fn children_json(&self, children: &[NodeId], keep: Option<&HashSet<NodeId>>) -> Vec<Value> {
        children
            .iter()
            .filter(|c| keep.is_none_or(|k| k.contains(c)))
            .map(|c| self.node_json(*c, keep))
            .collect()
    }

    fn node_json(&self, id: NodeId, keep: Option<&HashSet<NodeId>>) -> Value {
        let Some(node) = self.node(id) else { return Value::Null };
        let mut obj = Map::new();
        let x = vw(node.x);
        let y = vw(node.y);
        match &node.kind {
            Kind::Problem(p) => {
                obj.insert("typeElement".into(), if p.procedure { "Procedure" } else { "Probleme" }.into());
                obj.insert("abscisse".into(), x.into());
                obj.insert("ordonnee".into(), y.into());
                obj.insert("libelle".into(), p.label.clone().into());
                obj.insert("listeDonnes".into(), split_information(&p.inputs));
                obj.insert("listeResultats".into(), split_information(&p.outputs));
                match (p.subplan, keep) {
                    (Some(sub), None) if self.topmost_root(sub).is_some() => {
                        let top = self.topmost_root(sub).unwrap();
                        let top_node = self.node(top).unwrap();
                        let mut children = match self.node_to_json(top).get("enfants") {
                            Some(Value::Array(c)) => c.clone(),
                            _ => Vec::new(),
                        };
                        for c in &mut children {
                            shift_tree(c, node.x - top_node.x, node.y - top_node.y);
                        }
                        obj.insert("enfants".into(), Value::Array(children));
                        obj.insert("estDecomposeAilleurs".into(), true.into());
                    }
                    _ => {
                        obj.insert("enfants".into(), Value::Array(self.children_json(&p.children, keep)));
                    }
                }
            }
            Kind::Alternative(a) => {
                obj.insert(
                    "typeElement".into(),
                    if a.is_switch() { "StructureSwitch" } else { "StructureSi" }.into(),
                );
                obj.insert("abscisse".into(), x.into());
                obj.insert("ordonnee".into(), y.into());
                if let Some(expr) = &a.switch_expression {
                    obj.insert("expressionATester".into(), expr.clone().into());
                }
                let conditions: Vec<Value> = a
                    .conditions
                    .iter()
                    .map(|c| {
                        json!({
                            "typeElement": "Condition",
                            "libelle": c.label,
                            "enfants": self.children_json(&c.children, keep),
                        })
                    })
                    .collect();
                obj.insert("conditions".into(), Value::Array(conditions));
            }
            Kind::Loop(l) => {
                match &l.bounds {
                    None => {
                        obj.insert("typeElement".into(), "StructureIterativeNonBornee".into());
                        obj.insert("abscisse".into(), x.into());
                        obj.insert("ordonnee".into(), y.into());
                    }
                    Some(b) => {
                        obj.insert("typeElement".into(), "StructureIterativeBornee".into());
                        obj.insert("abscisse".into(), x.into());
                        obj.insert("ordonnee".into(), y.into());
                        obj.insert("variableAIterer".into(), b.variable.clone().into());
                        obj.insert("borneInferieure".into(), b.lower.clone().into());
                        obj.insert("borneSuperieure".into(), b.upper.clone().into());
                        obj.insert("pas".into(), b.step.clone().into());
                        obj.insert("croissant".into(), b.increasing.into());
                    }
                }
                obj.insert("enfants".into(), Value::Array(self.children_json(&l.children, keep)));
            }
            Kind::Exit => {
                obj.insert("typeElement".into(), "ConditionSortie".into());
                obj.insert("abscisse".into(), x.into());
                obj.insert("ordonnee".into(), y.into());
            }
        }
        Value::Object(obj)
    }

    /// `Editeur.copy(false)`: the selected elements whose parent isn't selected, each
    /// with its selected descendants. Positions are absolute.
    pub fn selection_to_json(&self, selection: &[NodeId]) -> Vec<Value> {
        let keep: HashSet<NodeId> = selection.iter().copied().collect();
        selection
            .iter()
            .filter(|id| {
                self.node(**id)
                    .is_some_and(|n| n.parent.is_none_or(|p| !keep.contains(&p.node)))
            })
            .map(|id| self.node_to_json_filtered(*id, &keep))
            .collect()
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Null => false,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `innerText.split(",")` of a données/résultats field.
pub fn split_information(text: &str) -> Value {
    Value::Array(text.split(',').map(|s| Value::String(s.to_owned())).collect())
}

/// Shift the coordinates of an element JSON and of its whole subtree (children and
/// condition branches, for every structure type).
pub fn shift_tree(value: &mut Value, dx: f64, dy: f64) {
    let Some(obj) = value.as_object_mut() else { return };
    for (key, delta) in [("abscisse", dx), ("ordonnee", dy)] {
        if let Some(v) = obj.get_mut(key) {
            let current = match v {
                Value::String(s) => parse_float(s).unwrap_or(0.0),
                Value::Number(n) => n.as_f64().unwrap_or(0.0),
                _ => 0.0,
            };
            *v = Value::String(vw(current + delta));
        }
    }
    if let Some(Value::Array(children)) = obj.get_mut("enfants") {
        for c in children {
            shift_tree(c, dx, dy);
        }
    }
    if let Some(Value::Array(conditions)) = obj.get_mut("conditions") {
        for cond in conditions {
            if let Some(Value::Array(children)) = cond.get_mut("enfants") {
                for c in children {
                    shift_tree(c, dx, dy);
                }
            }
        }
    }
}

/// Bounding box of positions (top-left corners) in an element list, children included.
pub fn json_min_position(items: &[Value]) -> Option<(f64, f64)> {
    let mut min: Option<(f64, f64)> = None;
    fn walk(v: &Value, min: &mut Option<(f64, f64)>) {
        let Some(obj) = v.as_object() else { return };
        if obj.contains_key("abscisse") {
            let (x, y) = (coord(obj, "abscisse"), coord(obj, "ordonnee"));
            *min = Some(match *min {
                Some((mx, my)) => (mx.min(x), my.min(y)),
                None => (x, y),
            });
        }
        for c in array(obj, "enfants") {
            walk(c, min);
        }
        for cond in array(obj, "conditions") {
            if let Some(o) = cond.as_object() {
                for c in array(o, "enfants") {
                    walk(c, min);
                }
            }
        }
    }
    for item in items {
        walk(item, &mut min);
    }
    min
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_both_versions() {
        assert_eq!(decode_document(json!([])).unwrap().0, 0);
        assert_eq!(decode_document(json!({"version": 1, "algorithm": []})).unwrap().0, 1);
        assert!(decode_document(json!({"version": 2, "algorithm": []})).is_err());
        assert!(decode_document(json!({"version": 0, "algorithm": []})).is_err());
        assert!(decode_document(json!("x")).is_err());
    }

    #[test]
    fn information_join_matches_web_editor() {
        assert_eq!(join_information(Some(&json!(["", "a"]))), "a");
        assert_eq!(join_information(Some(&json!(["a", ""]))), "a,");
        assert_eq!(join_information(Some(&json!(["a", " b"]))), "a, b");
    }

    #[test]
    fn subplan_roundtrip_keeps_coordinates() {
        let src = json!([{
            "typeElement": "Probleme", "abscisse": "10vw", "ordonnee": "5vw", "libelle": "P",
            "listeDonnes": [""], "listeResultats": [""], "estDecomposeAilleurs": true,
            "enfants": [{
                "typeElement": "StructureSwitch", "abscisse": "12vw", "ordonnee": "15vw", "expressionATester": "x",
                "conditions": [{"typeElement": "Condition", "libelle": "1", "enfants": [
                    {"typeElement": "ConditionSortie", "abscisse": "14vw", "ordonnee": "25vw"}
                ]}]
            }]
        }, {"typeElement": "DictionnaireDonnee"}]);
        let doc = Document::from_json(src.as_array().unwrap());
        assert_eq!(doc.roots(MAIN_PLAN).len(), 1);
        assert_eq!(Value::Array(doc.to_json()), src);
    }
}
