//! File operations of an editor window: save, import, exports, closing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use futures::channel::oneshot;
use gpui::{Context, Window};
use serde_json::Value;

use crate::export;
use crate::model::{self, Document, MAIN_PLAN, NodeId, PlanId, format::serialize_document};
use crate::ui::editor::{Editor, ExportFormat};

/// Colours used in exported images (readable on paper whatever the UI theme).
fn export_theme() -> crate::theme::Theme {
    crate::theme::by_name("Thème Pacifique")
}

fn default_dir(path: Option<&Path>) -> PathBuf {
    path.and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(dirs::document_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn sanitize(name: &str) -> String {
    let s: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':') { '-' } else { c }).collect();
    if s.trim().is_empty() { "Sans titre".into() } else { s }
}

impl Editor {
    fn suggested(&self, suffix: &str, cx: &gpui::App) -> String {
        format!("{}{suffix}", sanitize(&self.title(cx)))
    }

    /// Ask where to write, then call `write` with the chosen path.
    fn save_dialog(
        &mut self,
        suggested: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        write: impl FnOnce(&mut Editor, PathBuf, &mut Window, &mut Context<Editor>) + 'static,
    ) {
        let dir = default_dir(self.path.as_deref());
        let rx = cx.prompt_for_new_path(&dir, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update_in(cx, |this, window, cx| write(this, path, window, cx));
            }
        })
        .detach();
    }

    fn report_error(&mut self, what: &str, err: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.show_message(what.to_owned(), err.to_string(), cx);
    }

    fn write_af(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        let text = serialize_document(self.doc.to_json());
        match std::fs::write(path, text) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.history.mark_saved();
                cx.notify();
                true
            }
            Err(e) => {
                self.report_error("Enregistrement impossible", e, cx);
                false
            }
        }
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        match self.path.clone() {
            Some(p) => {
                self.write_af(&p, cx);
            }
            None => self.save_as(window, cx),
        }
    }

    pub fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        let suggested = self.suggested(".af", cx);
        self.save_dialog(suggested, window, cx, |this, path, _, cx| {
            this.write_af(&path, cx);
        });
    }

    /// "Créer une copie": the same algorithm in a new window.
    pub fn create_copy(&mut self, cx: &mut Context<Self>) {
        let doc = Document::from_json(&self.doc.to_json());
        let title = format!("{} - copie", self.title(cx));
        crate::app::new_window(doc, None, title, false, cx);
    }

    pub fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.title_field.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all_text(cx);
        });
    }

    /// "Importer": merge a file into the main plan (one undoable step).
    pub fn import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| match crate::app::read_algorithm_file(&path) {
                Err(e) => this.report_error("Le fichier n'a pas été chargé correctement.", e, cx),
                Ok(file) => {
                    let was_empty = this.doc.is_empty();
                    let m = this.measure(window);
                    let before = this.doc.clone();
                    this.doc.load_json(MAIN_PLAN, &file.items, true);
                    if file.tabula_rasa && was_empty {
                        this.doc.prettify_plan(MAIN_PLAN, &m);
                    }
                    this.after_change(before, cx);
                }
            });
        })
        .detach();
    }

    /// "Prettify" of the active plan (one undoable step).
    pub fn prettify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        let m = self.measure(window);
        let plan = self.plan;
        let before = self.doc.clone();
        if self.doc.prettify_plan(plan, &m) {
            self.after_change(before, cx);
        }
    }

    // ---------------------------------------------------------------------------
    // Exports

    /// File > Exporter: images of every plan (png/jpg), the active plan (svg), a
    /// PDF of every plan, or the active plan's dictionary.
    pub fn export_document(&mut self, format: ExportFormat, window: &mut Window, cx: &mut Context<Self>) {
        self.end_editing(window, cx);
        match format {
            ExportFormat::Af => self.save(window, cx),
            ExportFormat::Png | ExportFormat::Jpg => {
                let plans = export::export_plans(&self.doc);
                let doc = self.doc.clone();
                let ext = if format == ExportFormat::Png { "png" } else { "jpg" };
                self.export_images(doc, plans, None, ext, window, cx);
            }
            ExportFormat::Svg => {
                let doc = self.doc.clone();
                let plan = self.plan;
                self.export_images(doc, vec![plan], None, "svg", window, cx);
            }
            ExportFormat::Pdf => {
                let suggested = self.suggested(".pdf", cx);
                self.save_dialog(suggested, window, cx, |this, path, window, cx| {
                    let m = this.measure(window);
                    match export::document_pdf(&this.doc, &m, &export_theme()) {
                        Ok(bytes) => {
                            if let Err(e) = std::fs::write(&path, bytes) {
                                this.report_error("Export impossible", e, cx);
                            }
                        }
                        Err(e) => this.report_error("Export impossible", e, cx),
                    }
                });
            }
            ExportFormat::Csv | ExportFormat::Md => {
                let ids = self.doc.plan_elements(self.plan);
                self.export_dictionary(ids, format, window, cx);
            }
        }
    }

    /// Write images of `plans` (restricted to `only`) as `<title>.<ext>`; extra
    /// plans get a numbered suffix.
    fn export_images(&mut self, doc: Document, plans: Vec<PlanId>, only: Option<HashSet<NodeId>>, ext: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if plans.is_empty() || doc.is_empty() {
            self.show_message("Rien à exporter", "L'algorithme est vide.", cx);
            return;
        }
        let suggested = self.suggested(&format!(".{ext}"), cx);
        self.save_dialog(suggested, window, cx, move |this, path, window, cx| {
            let m = this.measure(window);
            let theme = export_theme();
            for (i, plan) in plans.iter().enumerate() {
                let target = if i == 0 {
                    path.clone()
                } else {
                    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    path.with_file_name(format!("{stem} ({}).{ext}", i + 1))
                };
                let background = (ext == "jpg").then_some("#ffffff");
                let Some(svg) = export::plan_svg(&doc, *plan, &m, &theme, only.as_ref(), background) else { continue };
                let result: Result<Vec<u8>, String> = match ext {
                    "svg" => Ok(svg.into_bytes()),
                    "png" => export::png(&svg, export::RENDER_SCALE),
                    _ => export::jpeg(&svg, export::RENDER_SCALE).map(|(b, _, _)| b),
                };
                match result.and_then(|bytes| std::fs::write(&target, bytes).map_err(|e| e.to_string())) {
                    Ok(()) => {}
                    Err(e) => {
                        this.report_error("Export impossible", e, cx);
                        return;
                    }
                }
            }
        });
    }

    fn export_dictionary(&mut self, ids: Vec<NodeId>, format: ExportFormat, window: &mut Window, cx: &mut Context<Self>) {
        let csv = model::dictionary::to_csv_of(&self.doc, &ids);
        let (text, ext) = match format {
            ExportFormat::Md => (model::dictionary::csv_to_markdown(&csv), "md"),
            _ => (csv, "csv"),
        };
        let suggested = self.suggested(&format!("Dictionnaire.{ext}"), cx);
        self.save_dialog(suggested, window, cx, move |this, path, _, cx| {
            if let Err(e) = std::fs::write(&path, text) {
                this.report_error("Export impossible", e, cx);
            }
        });
    }

    /// "Exporter la sélection".
    pub fn export_selection(&mut self, format: ExportFormat, window: &mut Window, cx: &mut Context<Self>) {
        let ids = self.selection.clone();
        if ids.is_empty() {
            return;
        }
        match format {
            ExportFormat::Af => {
                let items = self.doc.selection_to_json(&ids);
                self.export_af_items(items, window, cx);
            }
            ExportFormat::Csv | ExportFormat::Md => self.export_dictionary(ids, format, window, cx),
            _ => {
                let only: HashSet<NodeId> = ids.into_iter().collect();
                let doc = self.doc.clone();
                let plan = self.plan;
                let ext = ext_of(format);
                self.export_images(doc, vec![plan], Some(only), ext, window, cx);
            }
        }
    }

    /// "Exporter le sous-arbre" of a problem.
    pub fn export_subtree(&mut self, id: NodeId, format: ExportFormat, window: &mut Window, cx: &mut Context<Self>) {
        let json = self.doc.node_to_json(id);
        match format {
            ExportFormat::Af => self.export_af_items(vec![json], window, cx),
            ExportFormat::Csv | ExportFormat::Md => {
                let mut ids = vec![id];
                ids.extend(self.doc.descendants(id));
                self.export_dictionary(ids, format, window, cx);
            }
            _ => {
                let doc = Document::from_json(&[json]);
                self.export_images(doc, vec![MAIN_PLAN], None, ext_of(format), window, cx);
            }
        }
    }

    fn export_af_items(&mut self, items: Vec<Value>, window: &mut Window, cx: &mut Context<Self>) {
        let text = serialize_document(items);
        let suggested = self.suggested(".af", cx);
        self.save_dialog(suggested, window, cx, move |this, path, _, cx| {
            if let Err(e) = std::fs::write(&path, text) {
                this.report_error("Export impossible", e, cx);
            }
        });
    }

    // ---------------------------------------------------------------------------
    // Closing

    /// Window close request: ask when there are unsaved changes.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_dirty() || self.close_confirmed {
            return true;
        }
        let rx = self.confirm_discard(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(true) = rx.await {
                let _ = this.update_in(cx, |this, window, _| {
                    this.close_confirmed = true;
                    window.remove_window();
                });
            }
        })
        .detach();
        false
    }

    /// Ask Save / Don't save / Cancel. Resolves to `true` when the window's content
    /// may be discarded (saved or deliberately dropped).
    pub fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) -> oneshot::Receiver<bool> {
        let (tx, rx) = oneshot::channel();
        if !self.is_dirty() {
            let _ = tx.send(true);
            return rx;
        }
        self.end_editing(window, cx);
        let title = self.title(cx);
        let answer = crate::app::ask_unsaved(window, &title, cx);
        cx.spawn_in(window, async move |this, cx| {
            match answer.await {
                Ok(0) => {
                    // Save, possibly through a save dialog.
                    let path = this.update(cx, |this, _| this.path.clone()).ok().flatten();
                    let path = match path {
                        Some(p) => Some(p),
                        None => {
                            let (dir, name) = this
                                .update(cx, |this, cx| (default_dir(None), this.suggested(".af", cx)))
                                .unwrap_or_else(|_| (PathBuf::from("."), "Sans titre.af".into()));
                            let rx = match cx.update(|_, cx| cx.prompt_for_new_path(&dir, Some(&name))) {
                                Ok(rx) => rx,
                                Err(_) => {
                                    let _ = tx.send(false);
                                    return;
                                }
                            };
                            rx.await.ok().and_then(|r| r.ok()).flatten()
                        }
                    };
                    let saved = match path {
                        Some(p) => this.update(cx, |this, cx| this.write_af(&p, cx)).unwrap_or(false),
                        None => false,
                    };
                    let _ = tx.send(saved);
                }
                Ok(1) => {
                    let _ = this.update(cx, |this, _| this.close_confirmed = true);
                    let _ = tx.send(true);
                }
                _ => {
                    let _ = tx.send(false);
                }
            }
        })
        .detach();
        rx
    }
}

fn ext_of(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Png => "png",
        ExportFormat::Jpg => "jpg",
        ExportFormat::Svg => "svg",
        ExportFormat::Pdf => "pdf",
        ExportFormat::Csv => "csv",
        ExportFormat::Md => "md",
        ExportFormat::Af => "af",
    }
}

