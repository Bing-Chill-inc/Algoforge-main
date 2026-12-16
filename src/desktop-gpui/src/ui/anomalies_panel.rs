//! The design-anomaly drawer (`anomalies/integration.ts`): debounced analysis,
//! counts, filters, navigation and one-click fixes.

use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, SharedString, Task, Window, div, prelude::*, px};

use crate::anomalies::{self, Capture, Finding, FixOutcome, Severity};
use crate::geometry::{ApproxMeasure, Point as VPoint};
use crate::model::NodeId;
use crate::ui::editor::{BASE_PX, ConfirmAction, Dialog, Editor};
use crate::ui::library_panel::panel_frame;
use crate::ui::widgets::button;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Errors,
    Warnings,
}

#[derive(Default)]
pub struct AnomaliesState {
    pub findings: Vec<Finding>,
    pub capture: Capture,
    pub filter: Filter,
    pub analyzing: bool,
    pub status: Option<String>,
    pub stale: Vec<String>,
    task: Option<Task<()>>,
    /// "Modifier ici" highlight: targets, severity, start.
    pub highlight: Option<(Vec<NodeId>, Severity, Instant)>,
    highlight_task: Option<Task<()>>,
}

const DEBOUNCE: Duration = Duration::from_millis(250);
const HIGHLIGHT: Duration = Duration::from_millis(3500);

impl Editor {
    pub fn anomaly_detection_active(&self) -> bool {
        self.settings.anomaly_detection && !self.exam
    }

    /// `scheduleScan`: analyse 250 ms after the last change.
    pub fn schedule_analysis(&mut self, cx: &mut Context<Self>) {
        if !self.anomaly_detection_active() {
            self.anomalies.findings.clear();
            self.anomalies.analyzing = false;
            self.anomalies.task = None;
            return;
        }
        self.anomalies.analyzing = true;
        self.anomalies.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            let _ = this.update(cx, |this, cx| this.run_analysis(cx));
        }));
    }

    pub fn run_analysis(&mut self, cx: &mut Context<Self>) {
        self.anomalies.task = None;
        if !self.anomaly_detection_active() {
            return;
        }
        let b = self.canvas_bounds.get();
        let mut viewport = (f64::from(f32::from(b.size.width)) / BASE_PX as f64, f64::from(f32::from(b.size.height)) / BASE_PX as f64);
        if viewport.0 <= 0.0 {
            viewport = (80.0, 45.0);
        }
        let (findings, capture) = anomalies::run(&self.doc, &ApproxMeasure, viewport);
        self.anomalies.findings = findings;
        self.anomalies.capture = capture;
        self.anomalies.analyzing = false;
        self.anomalies.stale.clear();
        cx.notify();
    }

    pub fn anomaly_counts(&self) -> (usize, usize) {
        let errors = self.anomalies.findings.iter().filter(|f| f.severity == Severity::Error).count();
        (errors, self.anomalies.findings.len() - errors)
    }

    /// Elements outlined after "Modifier ici" (`anomaly-target-*`).
    pub fn anomaly_marks(&self) -> Vec<(NodeId, bool)> {
        match &self.anomalies.highlight {
            Some((ids, sev, t)) if t.elapsed() < HIGHLIGHT => ids.iter().map(|id| (*id, *sev == Severity::Error)).collect(),
            _ => Vec::new(),
        }
    }

    fn target_nodes(&self, finding: &Finding) -> Vec<NodeId> {
        let mut out = Vec::new();
        for p in &finding.target_paths {
            if let Some(t) = self.anomalies.capture.targets.get(p) {
                let id = t.node();
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out
    }

    /// `navigateTo`: open the plan, select and outline the targets, scroll to them.
    pub fn navigate_to_finding(&mut self, finding: &Finding, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.target_nodes(finding);
        let Some(first) = targets.first().and_then(|id| self.doc.node(*id)) else { return };
        let plan = first.plan;
        self.end_editing(window, cx);
        self.go_to_plan(plan, cx);
        self.selection = targets.iter().copied().filter(|id| self.doc.node(*id).is_some_and(|n| n.plan == plan)).collect();
        // Centre the first target.
        let m = self.measure(window);
        let r = crate::geometry::visual_bounds(&self.doc, targets[0], &m);
        let b = self.canvas_bounds.get();
        let u = self.unit() as f64;
        let (w, h) = (f64::from(f32::from(b.size.width)) / u, f64::from(f32::from(b.size.height)) / u);
        self.set_scroll(VPoint::new(r.x + r.w / 2.0 - w / 2.0, r.y + r.h / 2.0 - h / 2.0));
        self.anomalies.highlight = Some((targets, finding.severity, Instant::now()));
        self.anomalies.highlight_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HIGHLIGHT).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
        cx.notify();
    }

    /// `applyFix`: confirm when needed, then `performFix`.
    pub fn request_fix(&mut self, finding: Finding, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fix) = &finding.fix else { return };
        if fix.requires_confirmation {
            let text = anomalies::confirmation_text(fix);
            let (message, detail) = text.split_once("\n\n").unwrap_or((&text, ""));
            self.dialog = Some(Dialog::Confirm {
                message: message.to_owned().into(),
                detail: detail.to_owned().into(),
                action: ConfirmAction::Anomaly(finding.clone()),
            });
            cx.notify();
            return;
        }
        self.perform_fix(&finding, window, cx);
    }

    pub fn perform_fix(&mut self, original: &Finding, window: &mut Window, cx: &mut Context<Self>) {
        let current = self
            .anomalies
            .findings
            .iter()
            .find(|f| f.fingerprint == original.fingerprint && f.fix.as_ref().map(|x| x.id) == original.fix.as_ref().map(|x| x.id))
            .cloned();
        let Some(current) = current else {
            self.anomalies.stale.push(original.fingerprint.clone());
            self.anomalies.status = Some("Ce résultat n’est plus à jour. Nouvelle analyse en cours…".into());
            self.run_analysis(cx);
            return;
        };
        self.end_editing(window, cx);
        let before = self.doc.clone();
        let capture = self.anomalies.capture.clone();
        let applied = match anomalies::apply_fix(&mut self.doc, &capture, &current) {
            FixOutcome::Applied => true,
            FixOutcome::Prettify(plan) => {
                self.go_to_plan(plan, cx);
                let m = self.measure(window);
                self.doc.prettify_plan(plan, &m)
            }
            FixOutcome::NotApplicable => false,
        };
        if applied {
            self.anomalies.status = None;
            self.after_change(before, cx);
        } else {
            self.anomalies.stale.push(original.fingerprint.clone());
            self.anomalies.status = Some("La correction n’est plus applicable. Nouvelle analyse en cours…".into());
        }
        self.run_analysis(cx);
    }

    pub fn render_anomalies(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme.clone();
        let filter = self.anomalies.filter;
        let filter_button = |id: &'static str, label: &'static str, f: Filter, cx: &mut Context<Self>| {
            let active = filter == f;
            div()
                .id(id)
                .flex_1()
                .h(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .text_size(px(12.))
                .cursor_pointer()
                .when(active, |d| d.bg(theme.title).text_color(theme.bg))
                .when(!active, |d| d.text_color(theme.fg).hover(|s| s.bg(theme.fg_semi_transparent)))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.anomalies.filter = f;
                    cx.notify();
                }))
        };
        let status = if self.anomalies.analyzing {
            Some("Analyse en cours…".to_owned())
        } else {
            self.anomalies.status.clone().or(Some("Analyse mise à jour automatiquement.".into()))
        };
        let visible: Vec<Finding> = self
            .anomalies
            .findings
            .iter()
            .filter(|f| match filter {
                Filter::All => true,
                Filter::Errors => f.severity == Severity::Error,
                Filter::Warnings => f.severity == Severity::Warning,
            })
            .cloned()
            .collect();

        let mut list: Vec<AnyElement> = Vec::new();
        if visible.is_empty() {
            list.push(div().p_2().text_size(px(13.)).text_color(theme.fg_forward).child("Aucune anomalie dans ce filtre.").into_any_element());
        }
        for severity in [Severity::Error, Severity::Warning] {
            let group: Vec<&Finding> = visible.iter().filter(|f| f.severity == severity).collect();
            if group.is_empty() {
                continue;
            }
            let color = if severity == Severity::Error { theme.error } else { theme.warning };
            let heading = if severity == Severity::Error { "Erreurs" } else { "Avertissements" };
            list.push(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .text_size(px(13.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.fg)
                    .child(div().flex_none().size(px(8.)).rounded_full().bg(color))
                    .child(heading)
                    .child(
                        div()
                            .px(px(6.))
                            .rounded_full()
                            .bg(color.opacity(0.18))
                            .text_size(px(11.))
                            .child(group.len().to_string()),
                    )
                    .into_any_element(),
            );
            let mut rules: Vec<&'static str> = Vec::new();
            for f in &group {
                if !rules.contains(&f.rule_id) {
                    rules.push(f.rule_id);
                }
            }
            for rule in rules {
                let items: Vec<&&Finding> = group.iter().filter(|f| f.rule_id == rule).collect();
                list.push(
                    div()
                        .px_4()
                        .pt_2()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme.fg_forward)
                        .child(items[0].title.to_uppercase())
                        .into_any_element(),
                );
                for f in items {
                    list.push(self.finding_card(f, color, cx));
                }
            }
        }

        panel_frame("Anomalies de conception", crate::assets::UiIcon::Anomalies, &theme, cx)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .mx_3()
                    .p(px(3.))
                    .gap(px(2.))
                    .rounded_lg()
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.bg)
                    .child(filter_button("filter-all", "Toutes", Filter::All, cx))
                    .child(filter_button("filter-errors", "Erreurs", Filter::Errors, cx))
                    .child(filter_button("filter-warnings", "Avertissements", Filter::Warnings, cx)),
            )
            .when_some(status, |d, s| d.child(div().px_4().pt_2().text_size(px(11.)).text_color(theme.fg_forward).child(s)))
            .child(div().id("anomaly-list").flex_1().overflow_y_scroll().pb_2().children(list))
            .into_any_element()
    }

    fn finding_card(&self, f: &Finding, color: gpui::Hsla, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let stale = self.anomalies.stale.contains(&f.fingerprint);
        let nav = f.clone();
        let fix = f.clone();
        div()
            .id(SharedString::from(format!("finding-{}", f.fingerprint)))
            .relative()
            .mx_3()
            .mt_2()
            .p_3()
            .pl_4()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_lg()
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg)
            .text_size(px(12.))
            .child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(color))
            .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::MEDIUM).text_color(theme.fg).child(f.message.clone()))
            .child(div().text_color(theme.fg_forward).child(f.explanation))
            .when_some(f.evidence.clone().filter(|e| !e.is_empty()), |d, e| {
                d.child(div().text_color(theme.fg).child(format!("Constat : {e}")))
            })
            .child(div().text_color(theme.fg_forward).child(format!("Suggestion : {}", f.suggestion)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .pt_1()
                    .child(button(SharedString::from(format!("nav-{}", f.fingerprint)), "Modifier ici", theme, false).on_click(
                        cx.listener(move |this, _, window, cx| this.navigate_to_finding(&nav, window, cx)),
                    ))
                    .when_some(f.fix.as_ref(), |d, x| {
                        d.child(
                            button(SharedString::from(format!("fix-{}", f.fingerprint)), x.label, theme, true)
                                .when(stale, |b| b.opacity(0.5))
                                .on_click(cx.listener(move |this, _, window, cx| this.request_fix(fix.clone(), window, cx))),
                        )
                    }),
            )
            .into_any_element()
    }
}
