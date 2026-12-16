//! Data dictionary (`DictionnaireDonnee`): variables are extracted from the active
//! plan's elements; types and meanings live in the document's dictionary maps.

use std::cmp::Ordering;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use super::document::*;

pub const DELETED_VARIABLE: &str = "*variable_supprimee*";
pub const UNDEFINED: &str = "Non défini";

/// `Type.allTypes`, offered as suggestions in the type field.
pub const BUILTIN_TYPES: [&str; 9] = [
    "Booléen",
    "Caractère",
    "Chaine de caractères",
    "Entier",
    "Entier positif",
    "Entier positif ou nul",
    "Entier négatif",
    "Entier négatif ou nul",
    "Nombre décimal",
];

pub const NAME_ERROR: &str = "Le nom doit comporter entre 2 et 60 caractères, commencer par une lettre, et ne peut contenir ni lettres accentuées, ni espaces, ni caractères spéciaux autres que _";
pub const TYPE_ERROR: &str = "Le type ne peut contenir ni nombre, ni caractères spéciaux autres que _";
pub const MEANING_ERROR: &str = "La signification ne peut être vide";

static NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z\u{C0}-\u{FF}()\[\]][a-zA-Z\u{C0}-\u{FF}0-9\s()\[\]]*$").unwrap());
static TYPE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-zA-Zéùàèïêç ]{2,70}$").unwrap());

pub fn valid_name(name: &str) -> bool {
    NAME_RE.is_match(name)
}

/// `nomCorrecte`: whether a listed variable is flagged as badly named.
pub fn name_is_correct(name: &str) -> bool {
    NAME_RE.is_match(name.trim())
}

pub fn valid_type(ty: &str) -> bool {
    TYPE_RE.is_match(ty)
}

pub fn valid_meaning(meaning: &str) -> bool {
    !meaning.trim().is_empty()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    pub ty: String,
    pub meaning: String,
    pub name_ok: bool,
}

/// Raw variable names contributed by one element (`extraireInformation`).
fn element_information(node: &Node) -> Vec<String> {
    let mut out = Vec::new();
    match &node.kind {
        Kind::Problem(p) => {
            let mut name = String::new();
            if let Some((before, _)) = p.label.split_once("<-") {
                name = before.trim().to_owned();
            }
            if let Some((before, _)) = p.label.split_once('←') {
                name = before.trim().to_owned();
            }
            if !name.is_empty() {
                out.push(name);
            }
            out.extend(p.inputs.trim().split(',').filter(|s| !s.is_empty()).map(|s| s.trim().to_owned()));
            // Results are not trimmed individually in the web editor.
            out.extend(p.outputs.trim().split(',').filter(|s| !s.is_empty()).map(str::to_owned));
        }
        Kind::Loop(Loop { bounds: Some(b), .. }) if !b.variable.is_empty() => out.push(b.variable.clone()),
        _ => {}
    }
    out
}

/// Approximation of `String.localeCompare` (accent and case insensitive first).
fn locale_cmp(a: &str, b: &str) -> Ordering {
    fn fold(s: &str) -> String {
        s.chars()
            .map(|c| match c {
                'à' | 'á' | 'â' | 'ä' | 'ã' | 'À' | 'Á' | 'Â' | 'Ä' | 'Ã' => 'a',
                'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
                'ì' | 'í' | 'î' | 'ï' | 'Ì' | 'Í' | 'Î' | 'Ï' => 'i',
                'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'Ò' | 'Ó' | 'Ô' | 'Ö' | 'Õ' => 'o',
                'ù' | 'ú' | 'û' | 'ü' | 'Ù' | 'Ú' | 'Û' | 'Ü' => 'u',
                'ç' | 'Ç' => 'c',
                c => c.to_lowercase().next().unwrap_or(c),
            })
            .collect()
    }
    fold(a).cmp(&fold(b)).then_with(|| b.cmp(a))
}

/// Variables of `plan` in display order (`effectuerDictionnaireDesDonnee` +
/// `genererDictionnaire`).
pub fn variables(doc: &Document, plan: PlanId) -> Vec<String> {
    variables_of(doc, &doc.plan_elements(plan))
}

/// Variables of a set of elements (the selection exports).
pub fn variables_of(doc: &Document, ids: &[NodeId]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for &id in ids {
        let Some(node) = doc.node(id) else { continue };
        for name in element_information(node) {
            if name == DELETED_VARIABLE {
                continue;
            }
            if !names.iter().any(|n| n.trim() == name.trim()) {
                names.push(name);
            }
        }
    }
    names.sort_by(|a, b| locale_cmp(a, b));
    names
}

fn non_empty(v: Option<&str>) -> Option<&str> {
    v.filter(|s| !s.is_empty())
}

pub fn rows(doc: &Document, plan: PlanId) -> Vec<Row> {
    variables(doc, plan)
        .into_iter()
        .map(|name| Row {
            ty: doc.dictionary.type_of(&name).unwrap_or(UNDEFINED).to_owned(),
            meaning: doc.dictionary.meaning_of(&name).unwrap_or(UNDEFINED).to_owned(),
            name_ok: name_is_correct(&name),
            name,
        })
        .collect()
}

/// Suggestions for the type field: built-in types plus those already used.
pub fn type_suggestions(doc: &Document) -> Vec<String> {
    let mut out: Vec<String> = BUILTIN_TYPES.iter().map(|s| (*s).to_owned()).collect();
    if let Some(types) = &doc.dictionary.types {
        for v in types.values().filter_map(Value::as_str) {
            if !out.iter().any(|t| t == v) {
                out.push(v.to_owned());
            }
        }
    }
    out
}

impl Document {
    /// `PlanTravail.renameInformation` over every plan.
    pub fn rename_information(&mut self, old: &str, new: &str) {
        if old.is_empty() {
            return;
        }
        let ids: Vec<NodeId> = self.all_nodes().map(|(id, _)| id).collect();
        for id in ids {
            let Some(node) = self.node_mut(id) else { continue };
            match &mut node.kind {
                Kind::Problem(p) => {
                    p.label = p.label.replacen(old, new, 1);
                    p.inputs = p.inputs.replacen(old, new, 1);
                    p.outputs = p.outputs.replacen(old, new, 1);
                }
                Kind::Alternative(a) => {
                    if a.is_switch() {
                        // The web editor overwrote the whole expression here; only the
                        // occurrences are replaced.
                        if let Some(expr) = &mut a.switch_expression {
                            *expr = expr.replace(old, new);
                        }
                    } else {
                        for c in &mut a.conditions {
                            c.label = c.label.replace(old, new);
                        }
                    }
                }
                Kind::Loop(Loop { bounds: Some(b), .. }) if b.variable == old => b.variable = new.to_owned(),
                _ => {}
            }
        }
    }

    /// "Modifier" in the dictionary panel.
    pub fn edit_variable(&mut self, old: &str, name: &str, ty: &str, meaning: &str) {
        self.rename_information(old, name);
        fn set(map: &mut Option<Map<String, Value>>, old: &str, name: &str, value: &str) {
            let map = map.get_or_insert_with(Map::new);
            map.remove(old);
            map.insert(name.to_owned(), Value::String(value.to_owned()));
        }
        set(&mut self.dictionary.types, old, name, ty);
        set(&mut self.dictionary.meanings, old, name, meaning);
    }

    /// "Supprimer" in the dictionary panel.
    pub fn remove_variable(&mut self, name: &str) {
        self.rename_information(name, DELETED_VARIABLE);
        for m in [&mut self.dictionary.types, &mut self.dictionary.meanings].into_iter().flatten() {
            m.remove(name);
        }
    }
}

pub fn to_csv(doc: &Document, plan: PlanId) -> String {
    to_csv_of(doc, &doc.plan_elements(plan))
}

pub fn to_csv_of(doc: &Document, ids: &[NodeId]) -> String {
    let mut out = String::from("Nom;Type;Signification\n");
    for name in variables_of(doc, ids) {
        let ty = non_empty(doc.dictionary.type_of(&name)).unwrap_or(UNDEFINED);
        let meaning = non_empty(doc.dictionary.meaning_of(&name)).unwrap_or(UNDEFINED);
        out.push_str(&format!("{name};{ty};{meaning}\n"));
    }
    out
}

/// `csvToMarkdown`.
pub fn csv_to_markdown(csv: &str) -> String {
    let mut out = String::new();
    for (i, row) in csv.split('\n').filter(|r| !r.is_empty()).enumerate() {
        let cols: Vec<&str> = row.split(';').collect();
        out.push_str(&format!("| {} |\n", cols.join(" | ")));
        if i == 0 {
            out.push_str(&format!("| {} |\n", vec!["---"; cols.len()].join(" | ")));
        }
    }
    out
}

pub fn to_markdown(doc: &Document, plan: PlanId) -> String {
    csv_to_markdown(&to_csv(doc, plan))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ElementType;

    fn problem(doc: &mut Document, label: &str, inputs: &str, outputs: &str) -> NodeId {
        let id = doc.add_node(MAIN_PLAN, 0.0, 0.0, ElementType::Problem.new_kind());
        let p = doc.problem_mut(id).unwrap();
        p.label = label.into();
        p.inputs = inputs.into();
        p.outputs = outputs.into();
        id
    }

    #[test]
    fn extraction_and_export() {
        let mut doc = Document::new();
        problem(&mut doc, "somme ← a + b", " a , b", "somme");
        problem(&mut doc, "x <- 1", "", "y, Z");
        assert_eq!(variables(&doc, MAIN_PLAN), vec![" Z", "a", "b", "somme", "x", "y"]);
        doc.edit_variable("a", "alpha", "Entier", "premier terme");
        assert_eq!(doc.problem(0).unwrap().inputs, " alpha , b");
        let csv = to_csv(&doc, MAIN_PLAN);
        assert!(csv.starts_with("Nom;Type;Signification\n Z;Non défini;Non défini\nalpha;Entier;premier terme\nb;Non défini;Non défini\n"), "{csv}");
        assert!(to_markdown(&doc, MAIN_PLAN).starts_with("| Nom | Type | Signification |\n| --- | --- | --- |\n"));
        doc.remove_variable("b");
        assert_eq!(doc.problem(0).unwrap().inputs, " alpha , *variable_supprimee*");
        assert!(!variables(&doc, MAIN_PLAN).contains(&"b".to_owned()));
    }

    #[test]
    fn validation() {
        assert!(valid_name("tab[i]"));
        assert!(!valid_name("1a"));
        assert!(valid_type("Entier positif"));
        assert!(!valid_type("int32"));
        assert!(!valid_meaning("  "));
    }
}
