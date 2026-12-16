//! Embeds the web editor's algorithm library (`front-editeur/src/Bibliotheque`)
//! as JSON, with the tree logic of `src/back/getBibliotheques.ts`.

use std::fs;
use std::path::Path;

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn sorted_dirs(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<_> = fs::read_dir(dir)
        .map(|it| it.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../front-editeur/src/Bibliotheque");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut categories = Vec::new();
    for cat in sorted_dirs(&root) {
        println!("cargo:rerun-if-changed={}", cat.display());
        let mut entries = Vec::new();
        for entry in sorted_dirs(&cat) {
            let name = read(&entry.join("nom.txt"));
            let folder = entry.file_name().unwrap().to_string_lossy().into_owned();
            entries.push(serde_json::json!({
                "name": if name.is_empty() { folder } else { name },
                "short_name": read(&entry.join("nomCourt.txt")),
                "description": read(&entry.join("descriptif.html")),
                "algorithm": read(&entry.join("algo.json")),
            }));
        }
        categories.push(serde_json::json!({ "name": read(&cat.join("nom.txt")), "entries": entries }));
    }
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("library.json");
    fs::write(out, serde_json::to_string(&categories).unwrap()).unwrap();
}
