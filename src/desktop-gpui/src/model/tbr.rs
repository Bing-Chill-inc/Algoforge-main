//! Tabula Rasa (`.tbr` / XML) import: a port of `Editeur.convertirTabulaRasaEnAlgoForge`.

use std::sync::LazyLock;

use regex::Regex;
use roxmltree::Node;
use serde_json::{Value, json};

use crate::model::{Document, MAIN_PLAN, vw};

/// Reference window width used to turn Tabula Rasa pixels into vw. The import
/// lays the algorithm out again right away, so the value barely matters.
const REFERENCE_WIDTH: f64 = 1440.0;

pub struct Imported {
    pub algorithm: Vec<Value>,
    pub name: String,
}

/// `estFichierTabulaRasa`.
pub fn is_tabula_rasa(file_name: &str, content: &str) -> bool {
    static ALGO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<\s*Algorithme[\s>]").unwrap());
    static ELEMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<\s*Elements[\s>]").unwrap());
    if file_name.to_lowercase().ends_with(".tbr") {
        return true;
    }
    content.trim_start().starts_with('<') && ALGO.is_match(content) && ELEMENTS.is_match(content)
}

fn clean(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

fn clean_assertion(text: &str) -> String {
    let t = clean(text);
    if t == "?" { String::new() } else { t }
}

fn child<'a, 'i>(node: Node<'a, 'i>, tag: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| c.is_element() && c.tag_name().name() == tag)
}

fn text_of(node: Node, tag: &str, default: &str) -> String {
    match child(node, tag) {
        Some(c) => c.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect(),
        None => default.to_owned(),
    }
}

fn position(node: Node) -> (String, String) {
    let raw = clean(&text_of(node, "Position", "0;0"));
    let mut parts = raw.split(';');
    let parse = |t: Option<&str>| {
        crate::model::parse_float(&t.unwrap_or("0").replacen(',', ".", 1)).unwrap_or(0.0) / REFERENCE_WIDTH * 100.0
    };
    let x = parse(parts.next());
    let y = parse(parts.next());
    (vw(x), vw(y))
}

/// `interpreterTitreIterationBornee`: (variable, lower, upper, step, increasing).
pub fn bounded_loop_title(raw: &str) -> (String, String, String, String, bool) {
    static ALLANT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^pour\s+(.+?)\s+allant\s+de\s+(.+?)\s+[aà]\s+(.+)$").unwrap());
    static DE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^pour\s+(.+?)\s+de\s+(.+?)\s+[aà]\s+(.+)$").unwrap());
    static TAILLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^pour\s+(.+?)\s+[aà]\s+la\s+taille\s+de\s+(.+)$").unwrap());
    static VARIABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^pour\s+(\S+)").unwrap());
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

    let title = SPACES.replace_all(&clean(raw), " ").into_owned();
    let mut default = ("i".to_owned(), "BORNE_INF".to_owned(), "BORNE_SUP".to_owned(), "1".to_owned(), true);
    if title.is_empty() {
        return default;
    }
    if let Some(c) = ALLANT.captures(&title).or_else(|| DE.captures(&title)) {
        let var = c[1].trim().to_owned();
        let lo = c[2].trim().to_owned();
        let hi = c[3].trim().to_owned();
        let increasing = match (crate::model::parse_float(&lo), crate::model::parse_float(&hi)) {
            (Some(a), Some(b)) => b >= a,
            _ => true,
        };
        let or = |v: String, d: &str| if v.is_empty() { d.to_owned() } else { v };
        return (or(var, "i"), or(lo, "BORNE_INF"), or(hi, "BORNE_SUP"), "1".into(), increasing);
    }
    if let Some(c) = TAILLE.captures(&title) {
        let var = c[1].trim();
        return (
            if var.is_empty() { "i".into() } else { var.into() },
            "0".into(),
            format!("taille({})", c[2].trim()),
            "1".into(),
            true,
        );
    }
    if let Some(c) = VARIABLE.captures(&title) {
        let var = c[1].trim();
        default.0 = if var.is_empty() { "i".into() } else { var.into() };
    }
    default
}

fn operations(node: Node) -> Vec<Value> {
    let Some(ops) = child(node, "operationsLogiques") else { return Vec::new() };
    ops.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "operation")
        .map(|op| {
            json!({
                "typeElement": "Condition",
                "libelle": clean(&text_of(op, "Titre", "")),
                "enfants": children(child(op, "Enfants")),
            })
        })
        .collect()
}

fn convert(node: Node) -> Option<Value> {
    let (x, y) = position(node);
    Some(match node.tag_name().name() {
        "Action" => json!({
            "typeElement": "Probleme",
            "abscisse": x, "ordonnee": y,
            "libelle": clean(&text_of(node, "Titre", "")),
            "listeDonnes": [clean_assertion(&text_of(node, "PreAssertion", ""))],
            "listeResultats": [clean_assertion(&text_of(node, "PostAssertion", ""))],
            "enfants": children(child(node, "Enfants")),
        }),
        "Condition" => json!({
            "typeElement": "StructureSi",
            "abscisse": x, "ordonnee": y,
            "conditions": operations(node),
        }),
        "ConditionMultiple" => json!({
            "typeElement": "StructureSwitch",
            "abscisse": x, "ordonnee": y,
            "expressionATester": clean(&text_of(node, "Titre", "")),
            "conditions": operations(node),
        }),
        "Iteration" => {
            let fixed = clean(&text_of(node, "IterationFixe", "0")) == "1";
            let enfants = children(child(node, "Enfants"));
            if !fixed {
                json!({
                    "typeElement": "StructureIterativeNonBornee",
                    "abscisse": x, "ordonnee": y,
                    "enfants": enfants,
                })
            } else {
                let (var, lo, hi, step, inc) = bounded_loop_title(&text_of(node, "Titre", ""));
                json!({
                    "typeElement": "StructureIterativeBornee",
                    "abscisse": x, "ordonnee": y,
                    "variableAIterer": var,
                    "borneInferieure": lo,
                    "borneSuperieure": hi,
                    "pas": step,
                    "croissant": inc,
                    "enfants": enfants,
                })
            }
        }
        "Sortie" => json!({"typeElement": "ConditionSortie", "abscisse": x, "ordonnee": y}),
        _ => return None,
    })
}

fn children(node: Option<Node>) -> Vec<Value> {
    node.map(|n| n.children().filter(|c| c.is_element()).filter_map(convert).collect()).unwrap_or_default()
}

/// `preparerXmlTabulaRasa`.
fn prepare(xml: &str) -> String {
    static DECL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^<\?xml[^>]*\?>").unwrap());
    static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)version\s*=\s*["']1\.1["']"#).unwrap());
    let content = xml.trim_start_matches('\u{feff}').trim_start();
    DECL.replace(content, |c: &regex::Captures| VERSION.replace(&c[0], r#"version="1.0""#).into_owned())
        .into_owned()
}

/// `convertirTabulaRasaEnAlgoForge`.
pub fn import(xml: &str) -> Result<Imported, String> {
    let prepared = prepare(xml);
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(&prepared, options)
        .map_err(|_| "Le XML Tabula Rasa est invalide.".to_owned())?;
    let algo = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "Algorithme")
        .ok_or_else(|| "Le fichier Tabula Rasa ne contient pas d'algorithme.".to_owned())?;
    let body = children(child(algo, "Elements"));
    // reorganiserDispositionAlgoV2 on the raw JSON (reference sizes).
    let mut tmp = Document::from_json(&body);
    tmp.layout_with_reference_sizes(MAIN_PLAN);
    let mut algorithm: Vec<Value> = tmp.to_json();
    algorithm.pop();
    algorithm.push(json!({"typeElement": "DictionnaireDonnee"}));
    Ok(Imported { algorithm, name: clean(&text_of(algo, "nom", "")) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.1" encoding="UTF-8"?>
<Algorithme><nom>Tri</nom><Elements>
  <Action><Position>10;20</Position><Titre>Trier</Titre><PreAssertion>t</PreAssertion><PostAssertion>?</PostAssertion>
    <Enfants>
      <Iteration><Position>0;0</Position><Titre>pour i allant de 1 à n</Titre><IterationFixe>1</IterationFixe><Enfants/></Iteration>
      <Condition><Position>0;0</Position><operationsLogiques>
        <operation><Titre>a = 1</Titre><Enfants><Sortie><Position>0;0</Position></Sortie></Enfants></operation>
        <operation><Titre>sinon</Titre><Enfants/></operation>
      </operationsLogiques></Condition>
    </Enfants>
  </Action>
</Elements></Algorithme>"#;

    #[test]
    fn imports_sample() {
        assert!(is_tabula_rasa("x.xml", SAMPLE));
        let imported = import(SAMPLE).unwrap();
        assert_eq!(imported.name, "Tri");
        let doc = Document::from_json(&imported.algorithm);
        assert_eq!(doc.plan_elements(MAIN_PLAN).len(), 4);
        let root = imported.algorithm[0].as_object().unwrap();
        assert_eq!(root["libelle"], "Trier");
        assert_eq!(root["listeResultats"], json!([""]));
        let loop_ = &root["enfants"][0];
        assert_eq!(loop_["borneSuperieure"], "n");
        assert_eq!(loop_["croissant"], true);
        assert_eq!(imported.algorithm.last().unwrap()["typeElement"], "DictionnaireDonnee");
    }

    #[test]
    fn loop_titles() {
        assert!(!bounded_loop_title("Pour k de 10 à 1").4);
        assert_eq!(bounded_loop_title("pour j à la taille de tab").2, "taille(tab)");
        assert_eq!(bounded_loop_title("pour x").0, "x");
    }
}
