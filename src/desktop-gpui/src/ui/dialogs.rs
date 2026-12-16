//! Dialogs: loop bounds (`InviteBornesPourSI`), "Ajouter à la bibliothèque"
//! (`InviteNouvelleBibliotheque`), confirmations, messages, shortcuts and about.

use gpui::{AnyElement, Context, Entity, MouseButton, SharedString, Subscription, Window, div, prelude::*, px};
use serde_json::Value;

use crate::geometry::{self, Point as VPoint};
use crate::model::*;
use crate::settings::CustomLibraryEntry;
use crate::ui::editor::{ConfirmAction, Dialog, Editor};
use crate::ui::text_field::{TextField, TextFieldEvent};
use crate::assets::UiIcon;
use crate::ui::widgets::{button, icon, input_box, label, new_input};

pub struct BoundsDialog {
    pub loop_id: NodeId,
    pub variable: Entity<TextField>,
    pub lower: Entity<TextField>,
    pub upper: Entity<TextField>,
    pub step: Entity<TextField>,
    pub increasing: bool,
    _subs: Vec<Subscription>,
}

pub struct AddToLibraryDialog {
    pub items: Vec<Value>,
    pub preview: Document,
    pub name: Entity<TextField>,
    pub short_name: Entity<TextField>,
    pub description: Entity<TextField>,
    pub error: bool,
}

const SHORTCUTS: [(&str, &str); 21] = [
    ("Outil pointeur", "⌘@ / ⌘²"),
    ("Outil Lier", "⌘1"),
    ("Outil Créer un problème", "⌘2"),
    ("Outil Créer une procédure", "⌘3"),
    ("Outil Créer une structure si", "⌘4"),
    ("Outil Créer une structure switch", "⌘5"),
    ("Outil Créer une structure itérative non bornée", "⌘6"),
    ("Outil Créer une structure itérative bornée", "⌘7"),
    ("Outil Créer une instruction d'arrêt", "⌘8"),
    ("Annuler", "⌘Z"),
    ("Rétablir", "⌘Y"),
    ("Copier", "⌘C"),
    ("Couper", "⌘X"),
    ("Coller", "⌘V"),
    ("Sélectionner tout", "⌘A"),
    ("Supprimer", "(⌘)Suppr / ⌘⌫"),
    ("Zoom avant", "⌘+ / ⌘ scroll haut"),
    ("Zoom arrière", "⌘- / ⌘ scroll bas"),
    ("Ouvrir la bibliothèque", "⌥B"),
    ("Ouvrir le dictionnaire", "⌥D"),
    ("Déplacer la sélection", "Flèches"),
];

impl Editor {
    // ---------------------------------------------------------------------------
    // Loop bounds

    pub fn open_bounds_dialog(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Kind::Loop(l)) = self.doc.node(id).map(|n| &n.kind) else { return };
        let b = l.bounds.clone().unwrap_or_default();
        let variable = new_input(b.variable.clone(), "Indice à itérer", false, window, cx);
        let lower = new_input(b.lower.clone(), "Borne inférieure", false, window, cx);
        let upper = new_input(b.upper.clone(), "Borne supérieure", false, window, cx);
        let step = new_input(b.step.clone(), "Pas", false, window, cx);
        let mut subs = Vec::new();
        for f in [&variable, &lower, &upper, &step] {
            subs.push(cx.subscribe_in(f, window, |this, _, ev: &TextFieldEvent, window, cx| match ev {
                TextFieldEvent::Submitted => this.validate_bounds(window, cx),
                TextFieldEvent::Cancelled => {
                    this.dialog = None;
                    this.refocus(window, cx);
                    cx.notify();
                }
                _ => {}
            }));
        }
        variable.update(cx, |f, cx| {
            f.focus(window, cx);
            f.select_all_text(cx);
        });
        self.dialog = Some(Dialog::Bounds(BoundsDialog {
            loop_id: id,
            variable,
            lower,
            upper,
            step,
            increasing: b.increasing,
            _subs: subs,
        }));
        cx.notify();
    }

    /// `InviteBornesPourSI.valider`: empty fields take the default values.
    pub fn validate_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Bounds(d)) = self.dialog.take() else { return };
        let get = |f: &Entity<TextField>, default: &str| {
            let t = f.read(cx).text().to_owned();
            if t.is_empty() { default.to_owned() } else { t }
        };
        let bounds = LoopBounds {
            variable: get(&d.variable, "i"),
            lower: get(&d.lower, "BORNE_INF"),
            upper: get(&d.upper, "BORNE_SUP"),
            step: get(&d.step, "1"),
            increasing: d.increasing,
        };
        let id = d.loop_id;
        self.selection.clear();
        self.apply(cx, |this| this.doc.set_loop_bounds(id, Some(bounds)));
        self.refocus(window, cx);
    }

    /// "Non borné": the loop becomes unbounded and keeps its links.
    pub fn bounds_to_unbounded(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Bounds(d)) = self.dialog.take() else { return };
        let id = d.loop_id;
        self.selection.clear();
        self.apply(cx, |this| this.doc.set_loop_bounds(id, None));
        self.refocus(window, cx);
    }

    fn render_bounds_dialog(&self, d: &BoundsDialog, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let m = self.measure(window);
        let origin = self.canvas_bounds.get().origin;
        let (x, y) = match self.doc.node(d.loop_id) {
            Some(n) => {
                let r = geometry::bounds(&self.doc, d.loop_id, &m);
                let p = self.to_canvas(VPoint::new(r.right() + 1.0, n.y));
                (origin.x + p.x, origin.y + p.y)
            }
            None => (origin.x + px(40.), origin.y + px(40.)),
        };
        let field = |f: &Entity<TextField>, w: f32| input_box(f, theme, false, 28.).w(px(w));
        let increasing = d.increasing;
        let select = div()
            .id("bounds-direction")
            .w(px(120.))
            .h(px(28.))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .rounded_md()
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .text_size(px(14.))
            .cursor_pointer()
            .child(if increasing { "croissant" } else { "décroissant" })
            .child("▾")
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(Dialog::Bounds(d)) = &mut this.dialog {
                    d.increasing = !d.increasing;
                }
                cx.notify();
            }));
        let popover = div()
            .id("bounds-dialog")
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .rounded(px(14.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_secondary)
            .shadow_lg()
            .text_color(theme.fg)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().flex().items_center().gap_2().child(label("Pour", theme).w(px(84.))).child(field(&d.variable, 290.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label("allant de", theme).w(px(84.)))
                    .child(field(&d.lower, 120.))
                    .child(label("à", theme).w(px(30.)))
                    .child(field(&d.upper, 124.)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label("avec un pas", theme).w(px(84.)))
                    .child(select)
                    .child(label("de", theme).w(px(30.)))
                    .child(field(&d.step, 124.)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(button("bounds-ok", "Valider", theme, true).on_click(cx.listener(|this, _, window, cx| this.validate_bounds(window, cx))))
                    .child(
                        button("bounds-unbounded", "Non borné", theme, false)
                            .on_click(cx.listener(|this, _, window, cx| this.bounds_to_unbounded(window, cx))),
                    ),
            );
        // Beside the loop, kept inside the window.
        gpui::deferred(gpui::anchored().position(gpui::point(x, y)).snap_to_window_with_margin(px(12.)).child(popover))
            .with_priority(1)
            .into_any_element()
    }

    // ---------------------------------------------------------------------------
    // Add to library

    pub fn open_add_to_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        let m = self.measure(window);
        let items = crate::model::clipboard::copy_json(&self.doc, &self.selection, &m);
        let preview = Document::from_json(&items);
        let name = new_input("", "Nom complet de l'algorithme", false, window, cx);
        let short_name = new_input("", "Nom court de l'algorithme", false, window, cx);
        let description = new_input("", "Description de l'algorithme", true, window, cx);
        name.update(cx, |f, cx| f.focus(window, cx));
        self.dialog = Some(Dialog::AddToLibrary(AddToLibraryDialog { items, preview, name, short_name, description, error: false }));
        cx.notify();
    }

    fn confirm_add_to_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::AddToLibrary(d)) = &mut self.dialog else { return };
        let name = d.name.read(cx).text().to_owned();
        if name.is_empty() {
            d.error = true;
            cx.notify();
            return;
        }
        let entry = CustomLibraryEntry {
            name,
            short_name: d.short_name.read(cx).text().to_owned(),
            description: d.description.read(cx).text().to_owned(),
            algorithm: Value::Array(d.items.clone()),
        };
        // Other windows may have changed the settings meanwhile.
        let mut settings = crate::settings::Settings::load();
        settings.custom_library.push(entry);
        settings.save();
        self.settings.custom_library = settings.custom_library;
        self.dialog = None;
        self.refocus(window, cx);
        cx.notify();
    }

    fn render_add_to_library(&self, d: &AddToLibraryDialog, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let preview = crate::ui::library_panel::preview(&d.preview, theme, 360., 200., window);
        modal(
            "add-library",
            theme,
            div()
                .w(px(420.))
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_size(px(18.)).text_color(theme.title).child("Ajouter un nouvel algorithme dans la bibliothèque"))
                .child(div().flex().justify_center().child(preview))
                .child(label("Nom", theme))
                .child(input_box(&d.name, theme, d.error, 30.))
                .when(d.error, |el| el.child(div().text_size(px(12.)).text_color(theme.error).child("Le nom est obligatoire.")))
                .child(label("Nom court", theme))
                .child(input_box(&d.short_name, theme, false, 30.))
                .child(label("Description", theme))
                .child(input_box(&d.description, theme, false, 90.))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            button("lib-add", "Ajouter", theme, true)
                                .on_click(cx.listener(|this, _, window, cx| this.confirm_add_to_library(window, cx))),
                        )
                        .child(button("lib-cancel", "Annuler", theme, false).on_click(cx.listener(|this, _, window, cx| {
                            this.dialog = None;
                            this.refocus(window, cx);
                            cx.notify();
                        }))),
                ),
            cx,
        )
    }

    // ---------------------------------------------------------------------------

    pub fn show_message(&mut self, message: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::Message { message: message.into(), detail: detail.into() });
        cx.notify();
    }

    pub fn render_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.take()?;
        let theme = self.theme.clone();
        let el = match &dialog {
            Dialog::Bounds(d) => self.render_bounds_dialog(d, window, cx),
            Dialog::AddToLibrary(d) => self.render_add_to_library(d, window, cx),
            Dialog::Shortcuts => modal(
                "shortcuts",
                &theme,
                div()
                    .w(px(460.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.title)
                            .mb_2()
                            .child("Raccourcis clavier"),
                    )
                    .children(SHORTCUTS.iter().map(|(a, k)| {
                        div()
                            .flex()
                            .justify_between()
                            .py_1()
                            .border_b_1()
                            .border_color(theme.border)
                            .text_size(px(13.))
                            .items_center()
                            .child(*a)
                            .child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded_md()
                                    .border_1()
                                    .border_color(theme.border)
                                    .bg(theme.bg)
                                    .text_size(px(12.))
                                    .text_color(theme.fg_forward)
                                    .child(*k),
                            )
                    }))
                    .child(close_row(&theme, cx)),
                cx,
            ),
            Dialog::About => modal(
                "about",
                &theme,
                div()
                    .w(px(380.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .items_center()
                    .child(icon(UiIcon::Logo, 88., theme.title))
                    .child(div().text_size(px(22.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(theme.title).child("AlgoForge"))
                    .child(label(format!("Éditeur d'algorithmes — application native (GPUI), version {}", env!("CARGO_PKG_VERSION")), &theme))
                    .child(label("Conception descendante par décomposition en sous-problèmes, structures alternatives et itératives, dictionnaire des données et détection d'anomalies.", &theme))
                    .child(close_row(&theme, cx)),
                cx,
            ),
            Dialog::Message { message, detail } => modal(
                "message",
                &theme,
                div()
                    .w(px(380.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(15.)).text_color(theme.fg).child(message.clone()))
                    .when(!detail.is_empty(), |d| d.child(label(detail.clone(), &theme)))
                    .child(close_row(&theme, cx)),
                cx,
            ),
            Dialog::Confirm { message, detail, action } => {
                let action = action.clone();
                modal(
                    "confirm",
                    &theme,
                    div()
                        .w(px(420.))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().text_size(px(15.)).text_color(theme.fg).child(message.clone()))
                        .when(!detail.is_empty(), |d| d.child(label(detail.clone(), &theme)))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .justify_end()
                                .child(button("confirm-ok", "Continuer", &theme, true).on_click(cx.listener(move |this, _, window, cx| {
                                    this.dialog = None;
                                    this.run_confirmed(action.clone(), window, cx);
                                })))
                                .child(button("confirm-cancel", "Annuler", &theme, false).on_click(cx.listener(|this, _, window, cx| {
                                    this.dialog = None;
                                    this.refocus(window, cx);
                                    cx.notify();
                                }))),
                        ),
                    cx,
                )
            }
        };
        self.dialog = Some(dialog);
        Some(el)
    }

    fn run_confirmed(&mut self, action: ConfirmAction, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            ConfirmAction::Anomaly(finding) => self.perform_fix(&finding, window, cx),
        }
        self.refocus(window, cx);
        cx.notify();
    }
}

fn close_row(theme: &crate::theme::Theme, cx: &mut Context<Editor>) -> impl IntoElement {
    div().w_full().flex().justify_end().mt_2().child(button("dialog-close", "Fermer", theme, true).on_click(cx.listener(|this, _, window, cx| {
        this.dialog = None;
        this.refocus(window, cx);
        cx.notify();
    })))
}

/// A centred modal box over a dimmed backdrop.
fn modal(id: &'static str, theme: &crate::theme::Theme, content: impl IntoElement, cx: &mut Context<Editor>) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::black().opacity(0.25))
        .occlude()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                // Click outside closes informative dialogs.
                if matches!(this.dialog, Some(Dialog::Shortcuts | Dialog::About | Dialog::Message { .. })) {
                    this.dialog = None;
                    this.refocus(window, cx);
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .id("modal-box")
                .p_5()
                .rounded(px(14.))
                .bg(theme.bg_secondary)
                .border_1()
                .border_color(theme.border)
                .shadow_lg()
                .text_color(theme.fg)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(content),
        )
        .into_any_element()
}
