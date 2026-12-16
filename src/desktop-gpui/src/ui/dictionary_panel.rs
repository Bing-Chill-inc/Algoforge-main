//! The data dictionary panel (`DictionnaireDonnee`): variables of the active
//! plan, editable name / type / meaning, deletion and exports.

use gpui::{AnyElement, Context, Entity, SharedString, Subscription, Window, div, prelude::*, px};

use crate::model::dictionary::{self, MEANING_ERROR, NAME_ERROR, TYPE_ERROR};
use crate::ui::editor::Editor;
use crate::ui::library_panel::panel_frame;
use crate::ui::text_field::{TextField, TextFieldEvent};
use crate::ui::widgets::{button, input_box, label, new_input};

#[derive(Default)]
pub struct DictionaryState {
    pub selected: Option<String>,
    pub name: Option<Entity<TextField>>,
    pub ty: Option<Entity<TextField>>,
    pub meaning: Option<Entity<TextField>>,
    pub confirm_delete: bool,
    /// Last validation message shown (`_lastErrorMsg`).
    pub error: Option<&'static str>,
    pub show_types: bool,
    _subs: Vec<Subscription>,
}

impl DictionaryState {
    pub fn init(&mut self, window: &mut Window, cx: &mut Context<Editor>) {
        let name = new_input("", "Nom", false, window, cx);
        let ty = new_input("", "Type", false, window, cx);
        let meaning = new_input("", "Signification", true, window, cx);
        for (field, which) in [(&name, 0), (&ty, 1), (&meaning, 2)] {
            self._subs.push(cx.subscribe(field, move |this: &mut Editor, f, ev: &TextFieldEvent, cx| {
                if matches!(ev, TextFieldEvent::Edited | TextFieldEvent::Focused) {
                    let text = f.read(cx).text().to_owned();
                    this.dictionary.error = field_error(which, &text);
                    if which == 1 {
                        this.dictionary.show_types = true;
                    } else if *ev == TextFieldEvent::Focused {
                        this.dictionary.show_types = false;
                    }
                    cx.notify();
                }
            }));
        }
        self.name = Some(name);
        self.ty = Some(ty);
        self.meaning = Some(meaning);
    }

    fn texts(&self, cx: &gpui::App) -> (String, String, String) {
        let t = |f: &Option<Entity<TextField>>| f.as_ref().map(|f| f.read(cx).text().to_owned()).unwrap_or_default();
        (t(&self.name), t(&self.ty), t(&self.meaning))
    }
}

fn field_error(which: usize, text: &str) -> Option<&'static str> {
    match which {
        0 if !dictionary::valid_name(text) => Some(NAME_ERROR),
        1 if !dictionary::valid_type(text) => Some(TYPE_ERROR),
        2 if !dictionary::valid_meaning(text) => Some(MEANING_ERROR),
        _ => None,
    }
}

impl Editor {
    fn select_variable(&mut self, row: &dictionary::Row, cx: &mut Context<Self>) {
        let d = &mut self.dictionary;
        d.selected = Some(row.name.clone());
        d.confirm_delete = false;
        d.show_types = false;
        for (f, text) in [(&d.name, &row.name), (&d.ty, &row.ty), (&d.meaning, &row.meaning)] {
            if let Some(f) = f {
                f.update(cx, |f, cx| f.set_text(text, cx));
            }
        }
        d.error = field_error(0, &row.name);
        cx.notify();
    }

    fn clear_variable_form(&mut self, cx: &mut Context<Self>) {
        let d = &mut self.dictionary;
        d.selected = None;
        d.confirm_delete = false;
        d.show_types = false;
        d.error = None;
        for f in [&d.name, &d.ty, &d.meaning].into_iter().flatten() {
            f.update(cx, |f, cx| f.set_text("", cx));
        }
        cx.notify();
    }

    fn dictionary_form_valid(&self, cx: &gpui::App) -> bool {
        let (n, t, m) = self.dictionary.texts(cx);
        self.dictionary.selected.is_some()
            && dictionary::valid_name(&n)
            && dictionary::valid_type(&t)
            && dictionary::valid_meaning(&m)
    }

    fn apply_variable_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dictionary_form_valid(cx) {
            return;
        }
        let Some(old) = self.dictionary.selected.clone() else { return };
        let (name, ty, meaning) = self.dictionary.texts(cx);
        self.end_editing(window, cx);
        self.apply(cx, |this| this.doc.edit_variable(&old, &name, &ty, &meaning));
        self.clear_variable_form(cx);
    }

    fn remove_variable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.dictionary.selected.clone() else { return };
        self.end_editing(window, cx);
        self.apply(cx, |this| this.doc.remove_variable(&name));
        self.clear_variable_form(cx);
    }

    pub fn render_dictionary(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let rows = dictionary::rows(&self.doc, self.plan);
        let selected = self.dictionary.selected.clone();
        let cell = |text: String, w: f32| div().w(px(w)).px_1().overflow_hidden().text_ellipsis().child(text);
        let header = div()
            .flex()
            .py_1()
            .text_size(px(11.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_color(theme.fg_forward)
            .border_b_1()
            .border_color(theme.border)
            .child(cell("NOM".into(), 100.))
            .child(cell("TYPE".into(), 80.))
            .child(cell("SIGNIFICATION".into(), 110.));
        let body = rows.into_iter().enumerate().map(|(i, row)| {
            let is_selected = selected.as_deref() == Some(row.name.as_str());
            let name_color = if row.name_ok { theme.fg } else { theme.error };
            let muted = |t: &str| if t == "Non défini" { theme.fg_forward.opacity(0.7) } else { theme.fg };
            let r = row.clone();
            div()
                .id(SharedString::from(format!("dico-row-{i}")))
                .flex()
                .py(px(5.))
                .rounded_md()
                .text_size(px(12.))
                .cursor_pointer()
                .when(is_selected, |d| d.bg(theme.title.opacity(0.14)))
                .when(!is_selected, |d| d.hover(|s| s.bg(theme.fg_semi_transparent)))
                .child(cell(row.name.clone(), 100.).text_color(name_color))
                .child(cell(row.ty.clone(), 80.).text_color(muted(&row.ty)))
                .child(cell(row.meaning.clone(), 110.).text_color(muted(&row.meaning)))
                .on_click(cx.listener(move |this, _, _, cx| this.select_variable(&r, cx)))
        }).collect::<Vec<_>>();

        let d = &self.dictionary;
        let valid = self.dictionary_form_valid(cx);
        let enabled = d.selected.is_some();
        let (name_t, ty_t, meaning_t) = d.texts(cx);
        let type_suggestions: Vec<String> = if d.show_types {
            dictionary::type_suggestions(&self.doc)
                .into_iter()
                .filter(|t| ty_t.is_empty() || t.to_lowercase().contains(&ty_t.to_lowercase()))
                .collect()
        } else {
            Vec::new()
        };
        let mut form = div().flex().flex_col().gap_1p5().p_3().border_t_1().border_color(theme.border);
        if let (Some(n), Some(t), Some(m)) = (&d.name, &d.ty, &d.meaning) {
            form = form
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().flex().flex_col().child(label("Nom", &theme)).child(input_box(n, &theme, enabled && !dictionary::valid_name(&name_t), 28.)))
                        .child(div().flex_1().flex().flex_col().child(label("Type", &theme)).child(input_box(t, &theme, enabled && !dictionary::valid_type(&ty_t), 28.))),
                )
                .when(!type_suggestions.is_empty(), |f| {
                    f.child(div().flex().flex_wrap().gap_1().children(type_suggestions.into_iter().enumerate().map(|(i, s)| {
                        let value = s.clone();
                        div()
                            .id(SharedString::from(format!("type-sugg-{i}")))
                            .px_1()
                            .rounded_sm()
                            .text_size(px(11.))
                            .bg(theme.bg)
                            .border_1()
                            .border_color(theme.border)
                            .cursor_pointer()
                            .child(s)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) = &this.dictionary.ty {
                                    t.update(cx, |f, cx| f.set_text(&value, cx));
                                }
                                this.dictionary.show_types = false;
                                this.dictionary.error = None;
                                cx.notify();
                            }))
                    })))
                })
                .child(label("Signification", &theme))
                .child(input_box(m, &theme, enabled && !dictionary::valid_meaning(&meaning_t), 60.));
        }
        let message = if d.confirm_delete { Some("Voulez-vous vraiment supprimer cette variable ?") } else if enabled { d.error } else { None };
        form = form.when_some(message, |f, msg| {
            f.child(div().text_size(px(11.)).text_color(if d.confirm_delete { theme.fg } else { theme.error }).child(msg))
        });
        let buttons = if d.confirm_delete {
            div()
                .flex()
                .gap_2()
                .child(button("dico-cancel-remove", "Annuler", &theme, false).on_click(cx.listener(|this, _, _, cx| {
                    this.dictionary.confirm_delete = false;
                    cx.notify();
                })))
                .child(button("dico-valid-remove", "Ok", &theme, true).on_click(cx.listener(|this, _, window, cx| this.remove_variable(window, cx))))
        } else {
            div()
                .flex()
                .gap_2()
                .child(
                    button("dico-valid", "Modifier", &theme, true)
                        .when(!valid, |b| b.opacity(0.5))
                        .on_click(cx.listener(|this, _, window, cx| this.apply_variable_edit(window, cx))),
                )
                .child(
                    button("dico-remove", "Supprimer", &theme, false)
                        .when(!enabled, |b| b.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.dictionary.selected.is_some() {
                                this.dictionary.confirm_delete = true;
                                cx.notify();
                            }
                        })),
                )
        };
        form = form.child(buttons);

        panel_frame("Dictionnaire des données", crate::assets::UiIcon::Dictionary, &theme, cx)
            .child(div().px_3().child(header))
            .child(div().id("dico-rows").flex_1().overflow_y_scroll().px_3().pt_1().children(body))
            .child(form)
            .into_any_element()
    }
}
