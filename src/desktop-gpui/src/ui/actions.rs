//! Actions, key bindings and their handlers on the editor.

use gpui::{App, Context, Div, KeyBinding, Window, actions, prelude::*};

use crate::model::ElementType;
use crate::ui::editor::{Editor, ExportFormat, Panel, Tool};

actions!(
    algoforge,
    [
        NewWindow,
        Open,
        Save,
        SaveAs,
        CreateCopy,
        Rename,
        Import,
        ExportAf,
        ExportPng,
        ExportJpg,
        ExportSvg,
        ExportPdf,
        ExportDictionaryCsv,
        ExportDictionaryMd,
        CloseWindow,
        Quit,
        Undo,
        Redo,
        Cut,
        Copy,
        Paste,
        Delete,
        SelectAll,
        Prettify,
        ToolPointer,
        ToolLink,
        ToolProblem,
        ToolProcedure,
        ToolSi,
        ToolSwitch,
        ToolUnboundedLoop,
        ToolBoundedLoop,
        ToolExit,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleLibrary,
        ToggleDictionary,
        ToggleAnomalies,
        ToggleAnomalyDetection,
        ThemePacifique,
        ThemeAlgoForge,
        ThemeFlashBang,
        Shortcuts,
        About,
        Tutorials,
        Cancel,
        NudgeLeft,
        NudgeRight,
        NudgeUp,
        NudgeDown,
    ]
);

pub const CONTEXT: &str = "Editor";

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    let mut bindings = vec![
        KeyBinding::new("cmd-n", NewWindow, None),
        KeyBinding::new("cmd-o", Open, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-s", Save, c),
        KeyBinding::new("cmd-shift-s", SaveAs, c),
        KeyBinding::new("cmd-w", CloseWindow, c),
        KeyBinding::new("cmd-z", Undo, c),
        KeyBinding::new("cmd-y", Redo, c),
        KeyBinding::new("cmd-shift-z", Redo, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("cmd-delete", Delete, c),
        KeyBinding::new("cmd-backspace", Delete, c),
        KeyBinding::new("backspace", Delete, c),
        KeyBinding::new("cmd-=", ZoomIn, c),
        KeyBinding::new("cmd-+", ZoomIn, c),
        KeyBinding::new("cmd-shift-=", ZoomIn, c),
        KeyBinding::new("cmd--", ZoomOut, c),
        KeyBinding::new("cmd-0", ZoomReset, c),
        KeyBinding::new("alt-b", ToggleLibrary, c),
        KeyBinding::new("alt-d", ToggleDictionary, c),
        KeyBinding::new("escape", Cancel, c),
        KeyBinding::new("left", NudgeLeft, c),
        KeyBinding::new("right", NudgeRight, c),
        KeyBinding::new("up", NudgeUp, c),
        KeyBinding::new("down", NudgeDown, c),
    ];
    // Tools: ⌘@ / ⌘² pointer, ⌘1 link, ⌘2–8 creation (and their AZERTY keys).
    for modifier in ["cmd", "ctrl"] {
        for key in ["@", "²", "`"] {
            let ks: &'static str = Box::leak(format!("{modifier}-{key}").into_boxed_str());
            bindings.push(KeyBinding::new(ks, ToolPointer, c));
        }
        let keys: [(&str, &str); 8] =
            [("1", "&"), ("2", "é"), ("3", "\""), ("4", "'"), ("5", "("), ("6", "§"), ("7", "è"), ("8", "!")];
        for (i, (digit, azerty)) in keys.into_iter().enumerate() {
            for key in [digit, azerty] {
                let ks: &'static str = Box::leak(format!("{modifier}-{key}").into_boxed_str());
                let b = match i {
                    0 => KeyBinding::new(ks, ToolLink, c),
                    1 => KeyBinding::new(ks, ToolProblem, c),
                    2 => KeyBinding::new(ks, ToolProcedure, c),
                    3 => KeyBinding::new(ks, ToolSi, c),
                    4 => KeyBinding::new(ks, ToolSwitch, c),
                    5 => KeyBinding::new(ks, ToolUnboundedLoop, c),
                    6 => KeyBinding::new(ks, ToolBoundedLoop, c),
                    _ => KeyBinding::new(ks, ToolExit, c),
                };
                bindings.push(b);
            }
        }
    }
    cx.bind_keys(bindings);
}

fn tool(t: Tool) -> impl Fn(&mut Editor, &mut Window, &mut Context<Editor>) {
    move |e, _, cx| e.select_tool(t, cx)
}

impl Editor {
    /// Attach every editor action handler to the root element.
    pub fn register_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        macro_rules! on {
            ($root:expr, $action:ty, $f:expr) => {
                $root.on_action(cx.listener(move |this: &mut Editor, _: &$action, window, cx| {
                    #[allow(clippy::redundant_closure_call)]
                    ($f)(this, window, cx)
                }))
            };
        }
        let mut r = root;
        r = on!(r, Save, |e: &mut Editor, w, cx| e.save(w, cx));
        r = on!(r, SaveAs, |e: &mut Editor, w, cx| e.save_as(w, cx));
        r = on!(r, Open, |_e: &mut Editor, w: &mut Window, cx: &mut Context<Editor>| crate::app::prompt_open(Some(w.window_handle()), cx));
        r = on!(r, CreateCopy, |e: &mut Editor, _w, cx| e.create_copy(cx));
        r = on!(r, Rename, |e: &mut Editor, w, cx| e.rename(w, cx));
        r = on!(r, Import, |e: &mut Editor, w, cx| e.import(w, cx));
        r = on!(r, ExportAf, |e: &mut Editor, w, cx| e.save(w, cx));
        r = on!(r, ExportPng, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Png, w, cx));
        r = on!(r, ExportJpg, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Jpg, w, cx));
        r = on!(r, ExportSvg, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Svg, w, cx));
        r = on!(r, ExportPdf, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Pdf, w, cx));
        r = on!(r, ExportDictionaryCsv, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Csv, w, cx));
        r = on!(r, ExportDictionaryMd, |e: &mut Editor, w, cx| e.export_document(ExportFormat::Md, w, cx));
        r = on!(r, CloseWindow, |e: &mut Editor, w: &mut Window, cx: &mut Context<Editor>| {
            if e.should_close(w, cx) {
                w.remove_window();
            }
        });
        r = on!(r, Undo, |e: &mut Editor, w, cx| e.undo(w, cx));
        r = on!(r, Redo, |e: &mut Editor, w, cx| e.redo(w, cx));
        r = on!(r, Cut, |e: &mut Editor, w, cx| e.cut(w, cx));
        r = on!(r, Copy, |e: &mut Editor, w, cx| e.copy(w, cx));
        r = on!(r, Paste, |e: &mut Editor, _w, cx| e.paste(None, cx));
        r = on!(r, Delete, |e: &mut Editor, _w, cx| e.delete_selection(cx));
        r = on!(r, SelectAll, |e: &mut Editor, _w, cx| e.select_all(cx));
        r = on!(r, Prettify, |e: &mut Editor, w, cx| e.prettify(w, cx));
        r = on!(r, ToolPointer, tool(Tool::Pointer));
        r = on!(r, ToolLink, tool(Tool::Link));
        r = on!(r, ToolProblem, tool(Tool::Create(ElementType::Problem)));
        r = on!(r, ToolProcedure, tool(Tool::Create(ElementType::Procedure)));
        r = on!(r, ToolSi, tool(Tool::Create(ElementType::Si)));
        r = on!(r, ToolSwitch, tool(Tool::Create(ElementType::Switch)));
        r = on!(r, ToolUnboundedLoop, tool(Tool::Create(ElementType::UnboundedLoop)));
        r = on!(r, ToolBoundedLoop, tool(Tool::Create(ElementType::BoundedLoop)));
        r = on!(r, ToolExit, tool(Tool::Create(ElementType::Exit)));
        r = on!(r, ZoomIn, |e: &mut Editor, _w, cx| e.zoom_in(cx));
        r = on!(r, ZoomOut, |e: &mut Editor, _w, cx| e.zoom_out(cx));
        r = on!(r, ZoomReset, |e: &mut Editor, _w, cx| e.set_zoom(1.0, None, cx));
        r = on!(r, ToggleLibrary, |e: &mut Editor, _w, cx| e.toggle_panel(Panel::Library, cx));
        r = on!(r, ToggleDictionary, |e: &mut Editor, _w, cx| e.toggle_panel(Panel::Dictionary, cx));
        r = on!(r, ToggleAnomalies, |e: &mut Editor, _w, cx| e.toggle_panel(Panel::Anomalies, cx));
        r = on!(r, ToggleAnomalyDetection, |e: &mut Editor, _w, cx| e.toggle_anomaly_detection(cx));
        r = on!(r, ThemePacifique, |e: &mut Editor, _w, cx| e.set_theme("Thème Pacifique", cx));
        r = on!(r, ThemeAlgoForge, |e: &mut Editor, _w, cx| e.set_theme("Thème AlgoForge", cx));
        r = on!(r, ThemeFlashBang, |e: &mut Editor, _w, cx| e.set_theme("Thème FlashBang", cx));
        r = on!(r, Shortcuts, |e: &mut Editor, _w, cx: &mut Context<Editor>| {
            e.dialog = Some(crate::ui::editor::Dialog::Shortcuts);
            cx.notify();
        });
        r = on!(r, About, |e: &mut Editor, _w, cx: &mut Context<Editor>| {
            e.dialog = Some(crate::ui::editor::Dialog::About);
            cx.notify();
        });
        r = on!(r, Cancel, |e: &mut Editor, _w, cx| e.cancel(cx));
        r = on!(r, NudgeLeft, |e: &mut Editor, _w, cx| e.nudge(-1.0, 0.0, cx));
        r = on!(r, NudgeRight, |e: &mut Editor, _w, cx| e.nudge(1.0, 0.0, cx));
        r = on!(r, NudgeUp, |e: &mut Editor, _w, cx| e.nudge(0.0, -1.0, cx));
        r = on!(r, NudgeDown, |e: &mut Editor, _w, cx| e.nudge(0.0, 1.0, cx));
        r
    }

    pub fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        if self.exam && panel != Panel::Dictionary {
            return;
        }
        self.panel = if self.panel == Some(panel) { None } else { Some(panel) };
        if panel == Panel::Anomalies && self.panel.is_some() && !self.settings.anomaly_detection {
            self.toggle_anomaly_detection(cx);
        }
        cx.notify();
    }

    pub fn toggle_anomaly_detection(&mut self, cx: &mut Context<Self>) {
        self.settings.anomaly_detection = !self.settings.anomaly_detection;
        let mut stored = crate::settings::Settings::load();
        stored.anomaly_detection = self.settings.anomaly_detection;
        stored.save();
        if !self.settings.anomaly_detection && self.panel == Some(Panel::Anomalies) {
            self.panel = None;
        }
        self.anomalies.highlight = None;
        if self.settings.anomaly_detection {
            self.run_analysis(cx);
        } else {
            self.schedule_analysis(cx);
        }
        cx.notify();
    }

    pub fn set_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        self.theme = crate::theme::by_name(name);
        self.settings.theme = name.to_owned();
        let mut stored = crate::settings::Settings::load();
        stored.theme = name.to_owned();
        stored.save();
        cx.notify();
    }
}
