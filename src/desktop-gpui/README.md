# AlgoForge Desktop (GPUI)

An experimental native rewrite of the AlgoForge editor (`src/front-editeur`) in Rust on
[GPUI](https://crates.io/crates/gpui). The look differs from the web editor; the goal is
**functional parity**: a document made here behaves the same and round-trips through the same
`.af` files as in the web or Electron editor.

## Run, build, test

Requires a stable Rust toolchain (tested with 1.100) on macOS.

```sh
cd src/desktop-gpui
cargo run --release                      # empty document
cargo run --release -- path/to/algo.af   # open files (also .algoforge, .json, .tbr, .xml)
cargo run --release -- --exam            # exam mode (no library, no anomalies)
cargo test                               # model, anomalies, prettify, TBR, export, round-trips
cargo clippy --all-targets               # clean
```

`build.rs` embeds the built-in library from `../front-editeur/src/Bibliotheque` at compile time.
Preferences (theme, zoom, anomaly detection, custom library entries) are stored as JSON in the
OS config directory (`~/Library/Application Support/AlgoForge/desktop-gpui-settings.json` on macOS).

`tests/fixtures/web_prettify.json` holds the positions that the web editor's own
`reorganiserDispositionAlgoV2` gives each library algorithm. The test
`model::prettify::web_parity` compares the port against it. After a change to the web layout code,
regenerate the fixture with `bun tools/web-prettify-fixture.ts`. The script lifts the layout
methods out of `Editeur.ts` by name and runs them under Bun.

## Layout

| Path | Contents |
| --- | --- |
| `src/model/` | Pure document model, no GPUI: elements, links, sub-plans, v0/v1 JSON format, label rewrites, undo history, clipboard, dictionary, prettify (port of `reorganiserDispositionAlgoV2`), Tabula Rasa import |
| `src/anomalies/` | Line-by-line port of `src/front-editeur/src/anomalies` (parser, snapshot, all 18 rules, fixes) |
| `src/geometry.rs`, `src/scene.rs` | Element sizes, anchors, link shapes; one scene shared by the canvas and the exports |
| `src/export.rs` | SVG, PNG/JPG (resvg), PDF, CSV/MD dictionary |
| `src/library.rs`, `src/settings.rs`, `src/theme.rs` | Library catalogue, preferences, the three themes |
| `src/ui/` | GPUI views: editor state, canvas, in-place text fields, context menu, panels, dialogs, actions, files |
| `src/app.rs`, `src/main.rs` | Windows, native menus, open/quit flow, argv and Finder file opening |
| `src/assets.rs`, `assets/icons/` | Interface icons embedded in the binary: the logo and tool/undo/library/dictionary icons exported from the web editor (`back/assetsDynamiques.ts`, `front-editeur/src/index.html`), plus a few simple line icons |

## Interface

The UI is native rather than a copy of the web page: a custom title bar (logo, editable title,
sub-plan breadcrumb, undo/redo/prettify, panel toggles), a floating tool dock and zoom control
over a dot-grid canvas, and side panels. The diagram keeps the AlgoForge notation; braces are
drawn as vector strokes (the web's glyph is compressed by `scaleX(0.75)`, which a plain glyph
can't match without overlapping neighbours), and hover/selection show as halos around shapes.

The canvas only lays out and paints what can show in the window (`scene::plan_shapes_in`):
elements whose area meets the viewport, links whose ends' bounding box does, and their text
fields (plus the field being edited, so it keeps the focus). Frame cost follows what is
visible rather than the size of the document.

## Parity

| Feature | Status |
| --- | --- |
| Open/save `.af` (v0 and v1, `vw` coordinates kept), 5 MB limit, open in place when empty | ✅ |
| Tabula Rasa import (`.tbr`/`.xml`) with automatic layout | ✅ |
| All element types, links (re-parenting rules, condition links), sub-plans ("Décomposer ailleurs/ici") | ✅ |
| Tools and shortcuts (⌘@/⌘1–8 and AZERTY keys), click-to-create, rubber band, drag, nudge, pan, zoom 10–500 % | ✅ |
| In-place text editing with the web rewrites (`<-`→`←`, `+=`, `++`, `&&`→`ET`…) | ✅ |
| Conditions: add/remove/insert/move; bounded-loop dialog; "Non borné" | ✅ |
| Context menu (same entries and order), exports of selection/sub-tree | ✅ |
| Clipboard JSON compatible with the web editor; undo/redo of every edit; unsaved-changes marker | ✅ |
| Prettify (positions identical to the web code on all 57 library algorithms, see below) | ✅ |
| Data dictionary (validation, rename across plans, delete, CSV/MD export) | ✅ |
| Library (search, preview, drag or click to insert, custom entries) | ✅ |
| Anomaly detection (18 rules, filters, navigation, one-click fixes) | ✅ |
| Exports: `.af`, `.png`, `.jpg`, `.svg`, `.pdf`, dictionary `.csv`/`.md` | ✅ |
| File menu (New, Open, Save, Save As, Créer une copie, Renommer, Import), Help menu, themes | ✅ |
| Prompt on close/quit with unsaved changes; `--exam` | ✅ |

### Deliberate differences (fixes)

- Switch-branch children keep their positions in sub-plans, paste and library drop.
- Renaming a dictionary variable replaces only whole occurrences inside switch expressions.
- Dictionary edits and imports are undoable.
- "Coller" from the context menu pastes at the click position (the web shows a "no paste" notice).
- Plain Backspace deletes the selection.
- The bounds dialog is prefilled with the loop's current values.
- The dictionary is live, so it has no refresh button.

### Known gaps

- Cloud save/load, analytics, the VS Code/Obsidian embedding protocol: web-only, out of scope.
- Glow and click-sound cosmetics; features the web leaves unimplemented (Partager, Supprimer,
  Rechercher).
- `.xls`/`.xlsx` dictionary exports are not offered (they are no-ops in the web editor).
- PDF pages are raster (one JPEG per plan), not vector.
- Image exports always use the Pacifique theme, as the web editor does.
- Prettify inherits the web layout's quirks. It places a problem as if its centre were near the
  left of its 30-unit box, so a label can land on a neighbouring exit icon (e.g. "Recherche de
  première occurrence – sans position – séparées"). The web editor does the same.
- Tested on macOS only. GPUI also targets Linux and Windows, but this crate has not been tried there.
