//! Application shell: windows, file opening, native menus, quit handling.

use std::path::{Path, PathBuf};

use gpui::{
    AnyWindowHandle, App, AppContext, Bounds, Global, Menu, MenuItem as OsMenuItem, PromptLevel, SystemMenuType, Window,
    WindowBounds, WindowHandle, WindowOptions, px, size,
};
use serde_json::Value;

use crate::model::{Document, MAIN_PLAN, format, tbr};
use crate::ui::actions::*;
use crate::ui::editor::Editor;

/// 5 MB, as the web editor.
pub const MAX_FILE_SIZE: u64 = 5_000_000;
pub const TUTORIALS_URL: &str = "https://bing-chill-inc.github.io/wikiforge";

#[derive(Default)]
pub struct AppState {
    pub windows: Vec<WindowHandle<Editor>>,
    pub exam: bool,
}

impl Global for AppState {}

/// A file's interpreted content (`interpreterFichierAlgorithme`).
pub struct Interpreted {
    pub items: Vec<Value>,
    pub name: String,
    pub tabula_rasa: bool,
}

pub fn file_stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Sans titre".into())
}

pub fn read_algorithm_file(path: &Path) -> Result<Interpreted, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_FILE_SIZE {
        return Err("Le fichier est trop volumineux (maximum 5 MégaOctets).".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if tbr::is_tabula_rasa(&name, &text) {
        let imported = tbr::import(&text)?;
        return Ok(Interpreted { items: imported.algorithm, name: imported.name, tabula_rasa: true });
    }
    let items = format::parse_document_text(&text).map_err(|e| e.to_string())?;
    Ok(Interpreted { items, name: String::new(), tabula_rasa: false })
}

pub fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("AlgoForge".into()),
            // The editor draws its own title bar (see `ui::root`).
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(px(14.), px(17.))),
        }),
        app_id: Some("fr.algoforge.desktop".into()),
        ..Default::default()
    }
}

/// Open a new editor window.
pub fn new_window(doc: Document, path: Option<PathBuf>, title: String, tabula_rasa: bool, cx: &mut App) {
    let exam = cx.try_global::<AppState>().is_some_and(|s| s.exam);
    let options = window_options(cx);
    let handle = cx.open_window(options, move |window, cx| {
        let editor = cx.new(|cx| Editor::new(doc, path, title, exam, window, cx));
        editor.update(cx, |e, cx| {
            if tabula_rasa {
                let m = e.measure(window);
                e.doc.prettify_plan(MAIN_PLAN, &m);
                e.history.reset();
            }
            e.refocus(window, cx);
        });
        let weak = editor.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |e, cx| e.should_close(window, cx)).unwrap_or(true)
        });
        editor
    });
    cx.spawn(async move |cx| {
        if let Ok(handle) = handle.await {
            cx.update(|cx| cx.global_mut::<AppState>().windows.push(handle));
        }
    })
    .detach();
    cx.activate(true);
}

/// Open a file: in place in `origin` if its document is empty, else in a new window.
pub fn open_path(path: PathBuf, origin: Option<AnyWindowHandle>, cx: &mut App) {
    let interpreted = read_algorithm_file(&path);
    let target = origin.and_then(|h| h.downcast::<Editor>()).filter(|h| {
        h.read(cx).map(|e| e.doc.is_empty() && !e.is_dirty()).unwrap_or(false)
    });
    match interpreted {
        Err(err) => {
            let message = format!("Le fichier n'a pas été chargé correctement.\n{err}");
            if let Some(h) = origin.and_then(|h| h.downcast::<Editor>()) {
                let _ = h.update(cx, |e, _, cx| e.show_message("Ouverture impossible", message, cx));
            } else {
                eprintln!("{message}");
            }
        }
        Ok(file) => {
            let title = if file.name.is_empty() { file_stem(&path) } else { file.name.clone() };
            // A Tabula Rasa file is converted: saving must not overwrite the XML.
            let save_path = (!file.tabula_rasa).then(|| path.clone());
            let doc = Document::from_json(&file.items);
            match target {
                Some(h) => {
                    let _ = h.update(cx, |e, window, cx| {
                        e.load_document(doc, save_path, title, cx);
                        if file.tabula_rasa {
                            let m = e.measure(window);
                            e.doc.prettify_plan(MAIN_PLAN, &m);
                            e.sync_fields(cx);
                        }
                    });
                }
                None => new_window(doc, save_path, title, file.tabula_rasa, cx),
            }
        }
    }
}

/// Quit after asking each dirty window.
pub fn quit(cx: &mut App) {
    let windows = cx.global::<AppState>().windows.clone();
    cx.spawn(async move |cx| {
        for w in windows {
            let Ok(receiver) = w.update(cx, |e, window, cx| e.confirm_discard(window, cx)) else { continue };
            match receiver.await {
                Ok(true) => {}
                _ => return,
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

pub fn set_menus(cx: &mut App) {
    let exam = cx.global::<AppState>().exam;
    let mut view = vec![
        OsMenuItem::action("Thème Pacifique", ThemePacifique),
        OsMenuItem::action("Thème AlgoForge", ThemeAlgoForge),
        OsMenuItem::action("Thème FlashBang", ThemeFlashBang),
        OsMenuItem::separator(),
        OsMenuItem::action("Zoom avant", ZoomIn),
        OsMenuItem::action("Zoom arrière", ZoomOut),
        OsMenuItem::action("Taille réelle", ZoomReset),
        OsMenuItem::separator(),
        OsMenuItem::action("Dictionnaire des données", ToggleDictionary),
    ];
    if !exam {
        view.insert(9, OsMenuItem::action("Bibliothèque", ToggleLibrary));
        view.push(OsMenuItem::action("Anomalies de conception", ToggleAnomalies));
        view.push(OsMenuItem::action("Détection des anomalies (expérimental)", ToggleAnomalyDetection));
    }
    cx.set_menus([
        Menu::new("AlgoForge").items([
            OsMenuItem::action("À propos d'AlgoForge", About),
            OsMenuItem::separator(),
            OsMenuItem::os_submenu("Services", SystemMenuType::Services),
            OsMenuItem::separator(),
            OsMenuItem::action("Quitter AlgoForge", Quit),
        ]),
        Menu::new("Fichier").items([
            OsMenuItem::action("Nouveau", NewWindow),
            OsMenuItem::action("Ouvrir…", Open),
            OsMenuItem::separator(),
            OsMenuItem::action("Enregistrer", Save),
            OsMenuItem::action("Enregistrer sous…", SaveAs),
            OsMenuItem::action("Créer une copie", CreateCopy),
            OsMenuItem::action("Renommer", Rename),
            OsMenuItem::separator(),
            OsMenuItem::action("Importer…", Import),
            OsMenuItem::submenu(Menu::new("Exporter").items([
                OsMenuItem::action("Algorithme (.af)", ExportAf),
                OsMenuItem::separator(),
                OsMenuItem::action("Image .png", ExportPng),
                OsMenuItem::action("Image .jpg", ExportJpg),
                OsMenuItem::action("Image .svg", ExportSvg),
                OsMenuItem::action("Document .pdf", ExportPdf),
                OsMenuItem::separator(),
                OsMenuItem::action("Dictionnaire .csv", ExportDictionaryCsv),
                OsMenuItem::action("Dictionnaire .md", ExportDictionaryMd),
            ])),
            OsMenuItem::separator(),
            OsMenuItem::action("Fermer la fenêtre", CloseWindow),
        ]),
        Menu::new("Édition").items([
            OsMenuItem::action("Annuler", Undo),
            OsMenuItem::action("Rétablir", Redo),
            OsMenuItem::separator(),
            OsMenuItem::action("Couper", Cut),
            OsMenuItem::action("Copier", Copy),
            OsMenuItem::action("Coller", Paste),
            OsMenuItem::action("Supprimer", Delete),
            OsMenuItem::action("Sélectionner tout", SelectAll),
            OsMenuItem::separator(),
            OsMenuItem::action("Réorganiser le plan (Prettify)", Prettify),
        ]),
        Menu::new("Affichage").items(view),
        Menu::new("Aide").items([
            OsMenuItem::action("Tutoriels", Tutorials),
            OsMenuItem::action("Raccourcis clavier", Shortcuts),
            OsMenuItem::action("À propos", About),
        ]),
    ]);
}

/// App-level actions (work without a focused editor).
pub fn register_global_actions(cx: &mut App) {
    cx.on_action(|_: &NewWindow, cx| new_window(Document::new(), None, "Sans titre".into(), false, cx));
    cx.on_action(|_: &Quit, cx| quit(cx));
    cx.on_action(|_: &Tutorials, cx| cx.open_url(TUTORIALS_URL));
    cx.on_action(|_: &Open, cx| {
        // No window has focus: open in a new one.
        prompt_open(None, cx);
    });
}

pub fn prompt_open(origin: Option<AnyWindowHandle>, cx: &mut App) {
    let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = rx.await {
            cx.update(|cx| {
                for p in paths {
                    open_path(p, origin, cx);
                }
            });
        }
    })
    .detach();
}

/// Ask Save / Don't save / Cancel; resolves to whether the window may close.
pub fn ask_unsaved(window: &mut Window, title: &str, cx: &mut App) -> futures::channel::oneshot::Receiver<usize> {
    window.prompt(
        PromptLevel::Warning,
        &format!("Enregistrer les modifications de « {title} » ?"),
        Some("Vos modifications seront perdues si vous ne les enregistrez pas."),
        &["Enregistrer", "Ne pas enregistrer", "Annuler"],
        cx,
    )
}
