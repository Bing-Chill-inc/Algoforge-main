use std::path::{Path, PathBuf};

use algoforge::model::format::{parse_document_text, serialize_document};
use algoforge::model::*;
use serde_json::Value;

fn library_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.file_name().is_some_and(|n| n == "algo.json") {
                out.push(p);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../front-editeur/src/Bibliotheque");
    let mut out = Vec::new();
    walk(&root, &mut out);
    out.sort();
    out
}

fn count_elements(items: &[Value]) -> usize {
    fn walk(v: &Value) -> usize {
        let Some(o) = v.as_object() else { return 0 };
        let mut n = usize::from(o.get("typeElement").and_then(Value::as_str).is_some_and(|t| t != "DictionnaireDonnee" && t != "Condition"));
        for key in ["enfants", "conditions"] {
            if let Some(Value::Array(a)) = o.get(key) {
                n += a.iter().map(walk).sum::<usize>();
            }
        }
        n
    }
    items.iter().map(walk).sum()
}

#[test]
fn library_algorithms_roundtrip() {
    let files = library_files();
    assert!(!files.is_empty(), "no library algorithms found");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let items = parse_document_text(&text).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let doc = Document::from_json(&items);
        let exported = doc.to_json();
        assert_eq!(count_elements(&items), count_elements(&exported), "{}", file.display());
        // Exporting is a fixed point after one load.
        let reparsed = parse_document_text(&serialize_document(exported.clone())).unwrap();
        let again = Document::from_json(&reparsed).to_json();
        assert_eq!(exported, again, "{}", file.display());
        assert!(doc == Document::from_json(&reparsed), "{}", file.display());
    }
}
