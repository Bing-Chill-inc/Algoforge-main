//! The web editor's three built-in themes (`Editeur.ts`).

use gpui::{Hsla, Rgba};

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Hsla,
    pub bg_secondary: Hsla,
    pub border: Hsla,
    pub fg: Hsla,
    pub fg_semi_transparent: Hsla,
    pub fg_transparent: Hsla,
    pub fg_forward: Hsla,
    pub good: Hsla,
    pub good_transparent: Hsla,
    pub error: Hsla,
    pub warning: Hsla,
    pub title: Hsla,
    pub border2: Hsla,
    pub bg_tertiary: Hsla,
    pub fg_hover: Hsla,
    pub fg_disabled: Hsla,
}

/// Parse `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub fn hex(s: &str) -> Hsla {
    let s = s.trim_start_matches('#');
    let v = u32::from_str_radix(s, 16).unwrap_or(0);
    let rgba = match s.len() {
        8 => v,
        6 => (v << 8) | 0xff,
        3 => {
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            (r * 17) << 24 | (g * 17) << 16 | (b * 17) << 8 | 0xff
        }
        _ => 0xff,
    };
    Rgba {
        r: ((rgba >> 24) & 0xff) as f32 / 255.,
        g: ((rgba >> 16) & 0xff) as f32 / 255.,
        b: ((rgba >> 8) & 0xff) as f32 / 255.,
        a: (rgba & 0xff) as f32 / 255.,
    }
    .into()
}

/// CSS hex of a colour (no alpha), for SVG export.
pub fn css(c: Hsla) -> String {
    let rgba: Rgba = c.into();
    let to = |f: f32| (f.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", to(rgba.r), to(rgba.g), to(rgba.b))
}

fn theme(name: &'static str, c: [&str; 16]) -> Theme {
    Theme {
        name,
        bg: hex(c[0]),
        bg_secondary: hex(c[1]),
        border: hex(c[2]),
        fg: hex(c[3]),
        fg_semi_transparent: hex(c[4]),
        fg_transparent: hex(c[5]),
        fg_forward: hex(c[6]),
        good: hex(c[7]),
        good_transparent: hex(c[8]),
        error: hex(c[9]),
        warning: hex(c[10]),
        title: hex(c[11]),
        border2: hex(c[12]),
        bg_tertiary: hex(c[13]),
        fg_hover: hex(c[14]),
        fg_disabled: hex(c[15]),
    }
}

pub fn themes() -> Vec<Theme> {
    vec![
        theme(
            "Thème Pacifique",
            [
                "#F2F5F8", "#E5EAF0", "#BECBDA", "#0C3245", "#BECBDA55", "#BECBDA11", "#33475C", "#8ABE5E", "#8ABE5E99",
                "#D85959", "#FFAD5A", "#1C719C", "#bdc6c9", "#F2F5F870", "#134D67", "#7E7D73",
            ],
        ),
        theme(
            "Thème AlgoForge",
            [
                "#161e27", "#0f141a", "#838787", "#F2FBFF", "#83878755", "#83878711", "#A6AAA9", "#D4E7C5", "#D4E7C599",
                "#FFA8A8", "#FFD6AD", "#34A5DA", "#1f2b38", "#1c273359", "#bdc6c9", "#a6aaa999",
            ],
        ),
        theme(
            "Thème FlashBang",
            [
                "#FFFFFF", "#FFFFFF", "#000000", "#000000", "#00000055", "#00000011", "#000000", "#00FF00", "#00FF0099",
                "#FF0000", "#FFA300", "#000000", "#000000", "#FFFFFF", "#888888", "#666666",
            ],
        ),
    ]
}

pub fn by_name(name: &str) -> Theme {
    let all = themes();
    all.iter().find(|t| t.name == name).cloned().unwrap_or_else(|| all[0].clone())
}
