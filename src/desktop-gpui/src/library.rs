//! The algorithm library: the catalogue embedded at build time plus the user's
//! own entries (`Bibliotheque`, `InviteNouvelleBibliotheque`).

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::model::format::shift_tree;

#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub name: String,
    pub short_name: String,
    /// HTML, as written in `descriptif.html`.
    pub description: String,
    /// The algorithm JSON text (an element array).
    pub algorithm: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Category {
    pub name: String,
    pub entries: Vec<Entry>,
}

pub static CATALOG: LazyLock<Vec<Category>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/library.json"))).unwrap_or_default()
});

impl Entry {
    /// Label in the list: the short name if any.
    pub fn label(&self) -> &str {
        if self.short_name.trim().is_empty() { self.name.trim() } else { self.short_name.trim() }
    }

    pub fn items(&self) -> Vec<Value> {
        serde_json::from_str::<Value>(&self.algorithm)
            .ok()
            .and_then(|v| match v {
                Value::Array(a) => Some(a),
                other => crate::model::format::decode_document(other).ok().map(|(_, a)| a),
            })
            .unwrap_or_default()
    }
}

/// `rechercher`: every space-separated term must appear in the description,
/// short name or name.
pub fn matches(entry: &Entry, query: &str) -> bool {
    let query = query.to_lowercase();
    if query.is_empty() {
        return false;
    }
    let description = entry.description.to_lowercase();
    let short = entry.short_name.to_lowercase();
    let name = entry.name.to_lowercase();
    query.split(' ').all(|t| description.contains(t) || short.contains(t) || name.contains(t))
}

/// Plain text of an HTML description (for the preview).
pub fn html_to_text(html: &str) -> String {
    static SVG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<svg.*?</svg>").unwrap());
    static BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</p>|<br\s*/?>|</li>|</h\d>").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\r]+").unwrap());
    static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\n\s*").unwrap());
    let text = SVG.replace_all(html, "");
    let text = BLOCK.replace_all(&text, "\n");
    let text = TAG.replace_all(&text, "");
    let text = text
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let text = SPACES.replace_all(&text, " ");
    LINES.replace_all(text.trim(), "\n").into_owned()
}

/// `_transformerAlgorithmeEnRelatif`: positions relative to the top centre of
/// the topmost root (a problem's centre is 15 to the right of its abscissa).
/// Children of every condition are shifted (the web editor forgot switches).
pub fn relative(items: &[Value]) -> Vec<Value> {
    let coord = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).and_then(crate::model::parse_float);
    let mut min_y = f64::INFINITY;
    let mut centre = (0.0, 0.0);
    for item in items {
        if let (Some(x), Some(y)) = (coord(item, "abscisse"), coord(item, "ordonnee"))
            && y < min_y
        {
            min_y = y;
            centre = (x, y);
        }
    }
    centre.0 += 15.0;
    let mut out = items.to_vec();
    for item in &mut out {
        if item.get("typeElement").and_then(Value::as_str) != Some("DictionnaireDonnee") {
            shift_tree(item, -centre.0, -centre.1);
        }
    }
    out.retain(|i| i.get("typeElement").and_then(Value::as_str) != Some("DictionnaireDonnee"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_is_embedded() {
        assert!(CATALOG.len() >= 5);
        let first = &CATALOG[0].entries[0];
        assert!(!first.items().is_empty());
        assert!(!html_to_text(&first.description).contains('<'));
        assert!(matches(first, &first.name.to_lowercase()));
        let rel = relative(&first.items());
        assert!(rel.iter().all(|v| v["typeElement"] != "DictionnaireDonnee"));
    }
}
