//! The algorithm library panel (`Bibliotheque`): search, categories, previews,
//! drag-and-drop or click to insert, and the user's own entries.

use std::collections::HashSet;

use gpui::{
    AnyElement, Context, Entity, ExternalPaths, MouseButton, Render, SharedString, Subscription, Window, canvas,
    div, prelude::*, px,
};
use serde_json::Value;

use crate::geometry::Point as VPoint;
use crate::library::{CATALOG, Entry, html_to_text, matches, relative};
use crate::model::{Document, MAIN_PLAN};
use crate::scene;
use crate::theme::Theme;
use crate::ui::editor::{Editor, MenuAction, MenuItem};
use crate::ui::text_field::{TextField, TextFieldEvent};
use crate::assets::UiIcon;
use crate::ui::widgets::{icon, icon_button, new_input};

/// What is dragged from the library onto the canvas.
#[derive(Clone)]
pub struct LibraryDrag {
    pub label: SharedString,
    /// Elements relative to the drop point.
    pub items: Vec<Value>,
    pub theme: Theme,
}

impl Render for LibraryDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(self.theme.title)
            .text_color(self.theme.bg)
            .text_size(px(13.))
            .child(self.label.clone())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum EntryRef {
    Builtin(usize, usize),
    Custom(usize),
}

#[derive(Default)]
pub struct LibraryState {
    pub search: Option<Entity<TextField>>,
    pub open: HashSet<usize>,
    pub hovered: Option<EntryRef>,
    _sub: Option<Subscription>,
}

/// Index of the "Personnalisés" category.
const CUSTOM: usize = usize::MAX;

impl LibraryState {
    pub fn init(&mut self, window: &mut Window, cx: &mut Context<Editor>) {
        let search = new_input("", "Chercher un algorithme...", false, window, cx);
        self._sub = Some(cx.subscribe(&search, |_, _, ev: &TextFieldEvent, cx| {
            if *ev == TextFieldEvent::Edited {
                cx.notify();
            }
        }));
        self.search = Some(search);
    }
}

fn custom_entry(e: &crate::settings::CustomLibraryEntry) -> Entry {
    Entry {
        name: e.name.clone(),
        short_name: e.short_name.clone(),
        description: e.description.clone(),
        algorithm: e.algorithm.to_string(),
    }
}

/// A miniature, non-interactive rendering of a document's main plan.
pub fn preview(doc: &Document, theme: &Theme, w: f32, h: f32, window: &mut Window) -> AnyElement {
    let m = crate::ui::editor::WindowMeasure { window, font: crate::ui::editor::ui_font() };
    let info = |id, slot| {
        let text = scene::slot_text(doc, id, slot).unwrap_or_default();
        crate::geometry::Measure::text_width(&m, &text, scene::LABEL_FONT * 0.7)
    };
    let opts = scene::SceneOptions { field_text: true, info_width: &info };
    let shapes = scene::plan_shapes(doc, MAIN_PLAN, &m, &opts);
    let Some(b) = scene::shapes_bounds(&shapes) else {
        return div().w(px(w)).h(px(h)).into_any_element();
    };
    let (bw, bh) = (b.w + 4.0, b.h + 4.0);
    let unit = (w as f64 / bw).min(h as f64 / bh) as f32;
    let scroll = VPoint::new(b.x - 2.0 - ((w / unit) as f64 - bw) / 2.0, b.y - 2.0);
    let theme = theme.clone();
    let bg = theme.bg;
    div()
        .w(px(w))
        .h(px(h))
        .rounded_md()
        .overflow_hidden()
        .bg(bg)
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, cx| {
                    crate::ui::canvas::paint_scene(bounds, &shapes, &[], false, None, unit, scroll, &theme, window, cx)
                },
            )
            .size_full(),
        )
        .into_any_element()
}

impl Editor {
    fn library_entries(&self) -> Vec<(usize, String, Vec<(EntryRef, Entry)>)> {
        let mut cats: Vec<(usize, String, Vec<(EntryRef, Entry)>)> = CATALOG
            .iter()
            .enumerate()
            .map(|(ci, c)| {
                (ci, c.name.trim().to_owned(), c.entries.iter().enumerate().map(|(ei, e)| (EntryRef::Builtin(ci, ei), e.clone())).collect())
            })
            .collect();
        if !self.settings.custom_library.is_empty() {
            cats.push((
                CUSTOM,
                "Personnalisés".into(),
                self.settings.custom_library.iter().enumerate().map(|(i, e)| (EntryRef::Custom(i), custom_entry(e))).collect(),
            ));
        }
        cats
    }

    pub fn library_entry(&self, r: EntryRef) -> Option<Entry> {
        match r {
            EntryRef::Builtin(c, e) => CATALOG.get(c)?.entries.get(e).cloned(),
            EntryRef::Custom(i) => self.settings.custom_library.get(i).map(custom_entry),
        }
    }

    /// Insert a library entry at the centre of the visible canvas.
    pub fn insert_library_entry(&mut self, r: EntryRef, cx: &mut Context<Self>) {
        let Some(entry) = self.library_entry(r) else { return };
        let b = self.canvas_bounds.get();
        let centre = self.to_model(gpui::point(b.origin.x + b.size.width / 2., b.origin.y + b.size.height / 3.));
        self.insert_json(&relative(&entry.items()), centre, cx);
    }

    pub fn delete_library_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut settings = crate::settings::Settings::load();
        if index < settings.custom_library.len() {
            settings.custom_library.remove(index);
            settings.save();
        }
        self.settings.custom_library = settings.custom_library;
        self.library.hovered = None;
        cx.notify();
    }

    pub fn on_drop_library(&mut self, drag: &LibraryDrag, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.to_model(window.mouse_position());
        self.insert_json(&drag.items, at, cx);
    }

    pub fn on_drop_files(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths.paths() {
            crate::app::open_path(path.clone(), Some(window.window_handle()), cx);
        }
    }

    pub fn render_library(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let query = self.library.search.as_ref().map(|s| s.read(cx).text().to_owned()).unwrap_or_default();
        let cats = self.library_entries();
        let mut list: Vec<AnyElement> = Vec::new();
        for (ci, name, entries) in cats {
            let matching: HashSet<EntryRef> =
                entries.iter().filter(|(_, e)| matches(e, &query)).map(|(r, _)| *r).collect();
            let open = if query.is_empty() { self.library.open.contains(&ci) } else { !matching.is_empty() };
            list.push(
                div()
                    .id(SharedString::from(format!("cat-{ci}")))
                    .flex()
                    .items_center()
                    .mx_1()
                    .px_2()
                    .py(px(6.))
                    .rounded_md()
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(theme.fg)
                    .cursor_pointer()
                    .hover(|s| s.bg(theme.fg_semi_transparent))
                    .gap_2()
                    .child(
                        icon(UiIcon::ChevronRight, 12., theme.fg_forward)
                            .when(open, |i| i.with_transformation(gpui::Transformation::rotate(gpui::radians(std::f32::consts::FRAC_PI_2)))),
                    )
                    .child(div().flex_1().min_w_0().child(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.library.open.remove(&ci) {
                            this.library.open.insert(ci);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if !open {
                continue;
            }
            for (r, e) in entries {
                let highlighted = matching.contains(&r);
                let drag = LibraryDrag { label: e.label().to_owned().into(), items: relative(&e.items()), theme: theme.clone() };
                let hovered = self.library.hovered == Some(r);
                list.push(
                    div()
                        .id(SharedString::from(format!("entry-{r:?}")))
                        .ml(px(28.))
                        .mr_1()
                        .px_2()
                        .py(px(5.))
                        .rounded_md()
                        .text_size(px(13.))
                        .text_color(theme.fg_forward)
                        .when(highlighted, |d| d.bg(theme.good_transparent).text_color(theme.fg))
                        .when(hovered && !highlighted, |d| d.bg(theme.fg_semi_transparent).text_color(theme.fg))
                        .cursor_grab()
                        .child(e.label().to_owned())
                        .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                            if *h {
                                this.library.hovered = Some(r);
                            } else if this.library.hovered == Some(r) {
                                this.library.hovered = None;
                            }
                            cx.notify();
                        }))
                        .on_drag(drag, |d: &LibraryDrag, _, _, cx| cx.new(|_| d.clone()))
                        .on_click(cx.listener(move |this, _, _, cx| this.insert_library_entry(r, cx)))
                        .when(matches!(r, EntryRef::Custom(_)), |d| {
                            d.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if let EntryRef::Custom(i) = r {
                                        this.open_menu_items(
                                            ev.position,
                                            vec![MenuItem::Action {
                                                label: "Supprimer de la bibliothèque".into(),
                                                shortcut: None,
                                                action: MenuAction::DeleteLibraryEntry(i),
                                                disabled: false,
                                            }],
                                            cx,
                                        );
                                    }
                                }),
                            )
                        })
                        .into_any_element(),
                );
            }
        }

        let preview_el = self.library.hovered.and_then(|r| self.library_entry(r)).map(|e| {
            let doc = Document::from_json(&e.items());
            // A floating card beside the panel, so the list under the mouse stays put.
            gpui::deferred(
                div()
                    .absolute()
                    .top(px(48.))
                    .right(px(PANEL_WIDTH + 8.))
                    .w(px(340.))
                    .max_h(px(560.))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg_secondary)
                    .shadow_lg()
                    .child(div().flex_none().child(preview(&doc, &theme, 316., 180., window)))
                    .child(div().flex_none().text_size(px(14.)).text_color(theme.title).child(e.name.trim().to_owned()))
                    .child(div().min_h_0().overflow_hidden().text_size(px(12.)).text_color(theme.fg).child(html_to_text(&e.description))),
            )
        });

        let search = self.library.search.clone();
        panel_frame("Bibliothèque", UiIcon::Library, &theme, cx)
            .when_some(search, |d, s| {
                d.child(
                    div().px_3().pb_2().child(
                        div()
                            .h(px(32.))
                            .px_2()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.bg)
                            .text_size(px(13.))
                            .text_color(theme.fg)
                            .child(icon(UiIcon::Search, 14., theme.fg_forward))
                            .child(div().flex_1().min_w_0().child(s)),
                    ),
                )
            })
            .child(div().id("library-list").flex_1().overflow_y_scroll().px_1().children(list))
            .children(preview_el)
            .into_any_element()
    }
}

/// Width of the side panels.
pub const PANEL_WIDTH: f32 = 320.;

/// The common side-panel frame with an icon, a title and a close button.
pub fn panel_frame(title: &'static str, ui_icon: UiIcon, theme: &Theme, cx: &mut Context<Editor>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(title)
        .relative()
        .flex_none()
        .w(px(PANEL_WIDTH))
        .h_full()
        .flex()
        .flex_col()
        .bg(theme.bg_secondary)
        .border_l_1()
        .border_color(theme.border)
        .text_color(theme.fg)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(44.))
                .pl_4()
                .pr_2()
                .child(icon(ui_icon, 16., theme.title))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme.title)
                        .child(title),
                )
                .child(
                    icon_button(SharedString::from(format!("{title}-close")), UiIcon::Close, theme, false, 26.)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.panel = None;
                            this.refocus(window, cx);
                            cx.notify();
                        })),
                ),
        )
}
