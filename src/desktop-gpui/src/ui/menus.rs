//! The canvas context menu (`MenuContextuel` and `genererOptionsContextuelles`).

use gpui::{AnyElement, Context, MouseButton, Pixels, Point, SharedString, Window, div, prelude::*, px};

use crate::assets::UiIcon;
use crate::model::*;
use crate::ui::widgets::icon;
use crate::ui::editor::{ContextMenu, Editor, ExportFormat, Hit, MenuAction, MenuItem, Tool};

fn action(label: &str, action: MenuAction) -> MenuItem {
    MenuItem::Action { label: label.to_owned().into(), shortcut: None, action, disabled: false }
}

fn shortcut(label: &str, keys: &str, a: MenuAction) -> MenuItem {
    MenuItem::Action { label: label.to_owned().into(), shortcut: Some(keys.to_owned().into()), action: a, disabled: false }
}

fn export_menu(label: &str, make: impl Fn(ExportFormat) -> MenuAction, dictionary: bool) -> MenuItem {
    let mut items = vec![
        MenuItem::Heading("Tout".into()),
        action(".af", make(ExportFormat::Af)),
        MenuItem::Heading("Algorithme".into()),
        action(".png", make(ExportFormat::Png)),
        action(".jpg", make(ExportFormat::Jpg)),
        action(".svg", make(ExportFormat::Svg)),
    ];
    if dictionary {
        items.push(MenuItem::Heading("Dictionnaire".into()));
        items.push(action(".csv", make(ExportFormat::Csv)));
        items.push(action(".md", make(ExportFormat::Md)));
    }
    MenuItem::Submenu { label: label.to_owned().into(), items }
}

impl Editor {
    pub fn open_menu_items(&mut self, position: Point<Pixels>, items: Vec<MenuItem>, cx: &mut Context<Self>) {
        self.context_menu = Some(ContextMenu { position, items, open_submenu: None });
        cx.notify();
    }

    pub fn open_context_menu(&mut self, position: Point<Pixels>, hit: Hit, cx: &mut Context<Self>) {
        let mut items = vec![shortcut("Annuler", "⌘Z", MenuAction::Undo), shortcut("Rétablir", "⌘Y", MenuAction::Redo)];
        if !self.selection.is_empty() {
            items.push(shortcut("Supprimer", "Suppr", MenuAction::Delete));
            items.push(shortcut("Couper", "⌘X", MenuAction::Cut));
            items.push(shortcut("Copier", "⌘C", MenuAction::Copy));
        }
        items.push(shortcut("Coller", "⌘V", MenuAction::Paste));

        match self.selection.len() {
            0 => {
                items.push(MenuItem::Separator);
                items.push(MenuItem::Submenu {
                    label: "Ajouter un élément".into(),
                    items: ElementType::ALL.iter().map(|t| action(t.menu_label(), MenuAction::Add(*t))).collect(),
                });
            }
            1 => {
                let options = self.element_options(self.selection[0]);
                if !options.is_empty() {
                    items.push(MenuItem::Separator);
                    items.extend(options);
                }
            }
            _ => {}
        }

        if !self.selection.is_empty() {
            items.push(MenuItem::Separator);
            items.push(export_menu("Exporter la sélection", MenuAction::ExportSelection, true));
            if !self.exam {
                items.push(action("Ajouter à la bibliothèque", MenuAction::AddToLibrary));
            }
            if let Some(target) = hit.node {
                items.push(action("Aligner la sélection ici", MenuAction::AlignHere(target)));
            }
        }
        self.open_menu_items(position, items, cx);
    }

    /// `genererOptionsContextuelles` of one element.
    fn element_options(&self, id: NodeId) -> Vec<MenuItem> {
        let mut out = Vec::new();
        let Some(node) = self.doc.node(id) else { return out };
        let decomposable = match &node.kind {
            Kind::Problem(p) => p.subplan.is_none(),
            Kind::Loop(_) => true,
            _ => false,
        };
        if decomposable {
            out.push(action("Décomposer", MenuAction::Decompose(ParentRef::new(id, 0))));
            if !self.doc.all_children(id).is_empty() {
                out.push(action("Délier tous les enfants", MenuAction::UnlinkChildren(id)));
            }
        }
        if node.parent.is_some() {
            out.push(action("Délier du parent", MenuAction::UnlinkFromParent(id)));
        }
        match &node.kind {
            Kind::Problem(p) => {
                if p.subplan.is_none() {
                    out.push(action("Décomposer ailleurs", MenuAction::DecomposeElsewhere(id)));
                } else {
                    out.push(action("Décomposer ici", MenuAction::DecomposeHere(id)));
                }
                out.push(export_menu("Exporter le sous-arbre", |f| MenuAction::ExportSubtree(id, f), true));
            }
            Kind::Alternative(a) => {
                out.push(action("Délier toutes les conditions", MenuAction::UnlinkConditions(id)));
                if !a.is_switch() && crate::anomalies::switch_candidate(&self.doc, id).is_some() {
                    out.push(action("Transformer en Switch", MenuAction::TransformToSwitch(id)));
                }
            }
            Kind::Loop(l) if l.bounds.is_none() => {
                out.push(action("Ajouter une condition d'arrêt", MenuAction::AddStopCondition(id)));
            }
            _ => {}
        }
        out
    }

    pub fn run_menu_action(&mut self, a: MenuAction, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menu = None;
        let at = self.mouse;
        match a {
            MenuAction::Undo => self.undo(window, cx),
            MenuAction::Redo => self.redo(window, cx),
            MenuAction::Delete => self.delete_selection(cx),
            MenuAction::Cut => self.cut(window, cx),
            MenuAction::Copy => self.copy(window, cx),
            MenuAction::Paste => self.paste(Some(at), cx),
            MenuAction::Add(t) => self.create_element(t, at, window, cx),
            MenuAction::Decompose(r) => {
                self.select_tool(Tool::Link, cx);
                self.link_source = Some(r);
            }
            MenuAction::UnlinkChildren(id) => self.apply(cx, |this| this.doc.unlink_all(ParentRef::new(id, 0))),
            MenuAction::UnlinkFromParent(id) => self.apply(cx, |this| this.doc.unlink(id)),
            MenuAction::UnlinkConditions(id) => self.apply(cx, |this| this.doc.unlink_all_slots(id)),
            MenuAction::DecomposeElsewhere(id) => {
                let mut plan = None;
                self.apply(cx, |this| plan = this.doc.decompose_elsewhere(id));
                if let Some(p) = plan {
                    self.go_to_plan(p, cx);
                }
            }
            MenuAction::DecomposeHere(id) => self.apply(cx, |this| {
                this.doc.decompose_here(id);
            }),
            MenuAction::AddStopCondition(id) => self.apply(cx, |this| {
                this.doc.add_stop_condition(id);
            }),
            MenuAction::TransformToSwitch(id) => {
                if let Some((variable, values)) = crate::anomalies::switch_candidate(&self.doc, id) {
                    self.apply(cx, |this| {
                        crate::anomalies::replace_if_with_switch(&mut this.doc, id, &variable, &values);
                    });
                }
            }
            MenuAction::ExportSelection(f) => self.export_selection(f, window, cx),
            MenuAction::ExportSubtree(id, f) => self.export_subtree(id, f, window, cx),
            MenuAction::AddToLibrary => self.open_add_to_library(window, cx),
            MenuAction::AlignHere(target) => {
                if let Some(y) = self.doc.node(target).map(|n| n.y) {
                    let ids = self.selection.clone();
                    self.apply(cx, |this| {
                        for id in ids {
                            if let Some(x) = this.doc.node(id).map(|n| n.x) {
                                this.doc.set_position(id, x, y);
                            }
                        }
                    });
                }
            }
            MenuAction::DeleteLibraryEntry(i) => self.delete_library_entry(i, cx),
        }
        cx.notify();
    }

    pub fn render_context_menu(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.context_menu.as_ref()?;
        let theme = self.theme.clone();
        let open_sub = menu.open_submenu;
        let items = menu.items.clone();
        let row = |id: SharedString| {
            div()
                .id(id)
                .flex()
                .justify_between()
                .gap_4()
                .px_3()
                .py(px(5.))
                .rounded_md()
                .text_size(px(13.))
                .cursor_pointer()
                .hover(|s| s.bg(theme.fg_semi_transparent))
        };
        let mut list = div()
            .id("context-menu")
            .min_w(px(220.))
            .p_1()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_secondary)
            .text_color(theme.fg)
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        for (i, item) in items.into_iter().enumerate() {
            match item {
                MenuItem::Heading(t) => {
                    list = list.child(div().px_3().pt_1().text_size(px(11.)).text_color(theme.fg_forward).child(t));
                }
                MenuItem::Separator => {
                    list = list.child(div().mx_2().my_1().h(px(1.)).bg(theme.border));
                }
                MenuItem::Action { label, shortcut, action, disabled } => {
                    list = list.child(
                        row(SharedString::from(format!("menu-{i}")))
                            .when(disabled, |d| d.opacity(0.5))
                            .child(label)
                            .children(shortcut.map(|s| div().text_color(theme.fg_forward).child(s)))
                            .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                                if *h && let Some(m) = &mut this.context_menu {
                                    m.open_submenu = None;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if !disabled {
                                    this.run_menu_action(action.clone(), window, cx);
                                }
                            })),
                    );
                }
                MenuItem::Submenu { label, items } => {
                    let open = open_sub == Some(i);
                    let mut entry = row(SharedString::from(format!("menu-{i}")))
                        .relative()
                        .items_center()
                        .child(label)
                        .child(icon(UiIcon::ChevronRight, 12., theme.fg_forward))
                        .on_hover(cx.listener(move |this, h: &bool, _, cx| {
                            if *h && let Some(m) = &mut this.context_menu {
                                m.open_submenu = Some(i);
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(m) = &mut this.context_menu {
                                m.open_submenu = Some(i);
                                cx.notify();
                            }
                        }));
                    if open {
                        let sub = div()
                            .absolute()
                            .left(px(212.))
                            .top(px(-4.))
                            .min_w(px(220.))
                            .p_1()
                            .rounded_md()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.bg_secondary)
                            .shadow_lg()
                            .children(items.into_iter().enumerate().map(|(j, sub)| match sub {
                                MenuItem::Heading(t) => {
                                    div().px_3().pt_1().text_size(px(11.)).text_color(theme.fg_forward).child(t).into_any_element()
                                }
                                MenuItem::Action { label, action, .. } => row(SharedString::from(format!("menu-{i}-{j}")))
                                    .child(label)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        cx.stop_propagation();
                                        this.run_menu_action(action.clone(), window, cx);
                                    }))
                                    .into_any_element(),
                                MenuItem::Separator => div().mx_2().my_1().h(px(1.)).bg(theme.border).into_any_element(),
                                MenuItem::Submenu { .. } => div().into_any_element(),
                            }));
                        entry = entry.child(sub);
                    }
                    list = list.child(entry);
                }
            }
        }
        Some(list.into_any_element())
    }
}
