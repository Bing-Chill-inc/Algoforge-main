//! Persisted preferences (the web editor keeps them in cookies): theme, zoom,
//! anomaly detection and custom library entries.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub zoom: f64,
    pub anomaly_detection: bool,
    pub custom_library: Vec<CustomLibraryEntry>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: "Thème Pacifique".into(), zoom: 1.0, anomaly_detection: false, custom_library: Vec::new() }
    }
}

/// An "Ajouter à la bibliothèque" entry (`elementsPersonnalises`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CustomLibraryEntry {
    pub name: String,
    pub short_name: String,
    pub description: String,
    /// The algorithm as the web editor's copy JSON (an element array).
    pub algorithm: serde_json::Value,
}

pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("AlgoForge"))
}

fn path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("desktop-gpui-settings.json"))
}

impl Settings {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, text);
        }
    }
}
