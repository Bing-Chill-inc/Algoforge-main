//! Interface icons, embedded in the binary. Most come from the web editor
//! (`back/assetsDynamiques.ts` and `front-editeur/src/index.html`); GPUI paints
//! them as masks tinted with the theme colours.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Logo,
    Pointer,
    Link,
    Problem,
    Procedure,
    Si,
    Switch,
    Loop,
    BoundedLoop,
    Exit,
    Undo,
    Redo,
    Prettify,
    Library,
    Dictionary,
    Anomalies,
    Close,
    ChevronRight,
    Search,
    Plus,
    Minus,
}

macro_rules! icons {
    ($($icon:ident => $file:literal),* $(,)?) => {
        impl UiIcon {
            pub fn path(self) -> SharedString {
                match self {
                    $(UiIcon::$icon => SharedString::new_static(concat!("icons/", $file)),)*
                }
            }
        }

        fn load_icon(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $file) => Some(include_bytes!(concat!("../assets/icons/", $file))),)*
                _ => None,
            }
        }

        const ALL: &[&str] = &[$(concat!("icons/", $file)),*];
    };
}

icons! {
    Logo => "logo.svg",
    Pointer => "pointer.svg",
    Link => "link.svg",
    Problem => "problem.svg",
    Procedure => "procedure.svg",
    Si => "si.svg",
    Switch => "switch.svg",
    Loop => "loop.svg",
    BoundedLoop => "bounded-loop.svg",
    Exit => "exit.svg",
    Undo => "undo.svg",
    Redo => "redo.svg",
    Prettify => "prettify.svg",
    Library => "library.svg",
    Dictionary => "dictionary.svg",
    Anomalies => "anomalies.svg",
    Close => "close.svg",
    ChevronRight => "chevron-right.svg",
    Search => "search.svg",
    Plus => "plus.svg",
    Minus => "minus.svg",
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(load_icon(path).map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(ALL.iter().filter(|p| p.starts_with(path)).map(|p| SharedString::new_static(p)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses() {
        for path in ALL {
            let data = load_icon(path).unwrap();
            resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default())
                .unwrap_or_else(|e| panic!("{path}: {e}"));
        }
    }
}
