//! AlgoForge desktop editor (GPUI).

use std::path::PathBuf;
use std::time::Duration;

use algoforge::app::{self, AppState};
use algoforge::model::Document;
use algoforge::ui::{actions, text_field};
use futures::StreamExt;
use gpui::App;

fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    // Percent-decode.
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(out).ok()?))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let exam = args.iter().any(|a| a == "--exam");
    let files: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();

    let (url_tx, mut url_rx) = futures::channel::mpsc::unbounded::<Vec<String>>();
    let application = gpui_platform::application().with_assets(algoforge::assets::Assets);
    application.on_open_urls(move |urls| {
        // Finder "Open with" and file associations arrive as file:// URLs.
        let _ = url_tx.unbounded_send(urls);
    });
    application.on_reopen(|cx| {
        if cx.windows().is_empty() {
            app::new_window(Document::new(), None, "Sans titre".into(), false, cx);
        }
    });
    application.run(move |cx: &mut App| {
        text_field::bind_keys(cx);
        actions::bind_keys(cx);
        cx.set_global(AppState { windows: Vec::new(), exam });
        app::register_global_actions(cx);
        app::set_menus(cx);

        for path in files.iter().cloned() {
            app::open_path(path, None, cx);
        }

        cx.spawn(async move |cx| {
            while let Some(urls) = url_rx.next().await {
                cx.update(|cx| {
                    for path in urls.iter().filter_map(|u| file_url_to_path(u)) {
                        app::open_path(path, None, cx);
                    }
                });
            }
        })
        .detach();

        // With no file to open, start on an empty document (after giving a
        // Finder open event a moment to arrive).
        let open_empty = files.is_empty();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            cx.update(|cx| {
                if open_empty && cx.windows().is_empty() {
                    app::new_window(Document::new(), None, "Sans titre".into(), false, cx);
                }
            });
        })
        .detach();

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
