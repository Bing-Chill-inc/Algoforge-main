//! The loop and exit icons (`assetsDynamiques.ts`), parametrised by colour.

use crate::scene::Icon;

pub fn view_box(icon: Icon) -> (f64, f64) {
    match icon {
        Icon::Loop => (550.4, 512.0),
        Icon::Exit => (320.3, 319.9),
    }
}

/// The icon's content (no `<svg>` wrapper), coloured with `color` (`#rrggbb`).
pub fn body(icon: Icon, color: &str) -> String {
    match icon {
        Icon::Loop => format!(
            r##"<g fill="{color}"><path d="M547.5,319.1c-3.7,6.1-10.3,9.9-17.4,9.9h-79.5c-7.1,0-13.7-3.8-17.4-9.9c-3.7-6.1-3.8-13.7-0.5-20l39.8-74.3c0.6-1.2,1.4-2.3,2.2-3.3c3.8-4.6,9.5-7.4,15.7-7.4c3.8,0,7.3,1,10.4,2.9c3.1,1.9,5.7,4.5,7.4,7.8l9.5,17.7l30.3,56.6C551.4,305.4,551.1,313,547.5,319.1z"/><path d="M502.6,325.2c-1.9,6.8-4.1,13.5-6.5,20C459.8,442.6,366,512,256,512C114.6,512,0,397.4,0,256S114.6,0,256,0c108.8,0,201.8,67.9,238.8,163.6c-6.5-3.3-13.7-5.1-21-5.1c-1,0-2,0-3,0.1C433.7,76.8,351.3,19.9,255.6,19.9C125.2,19.9,19.5,125.6,19.5,256s105.7,236.1,236.1,236.1c106.3,0,196.2-70.3,225.8-166.9H502.6z"/></g>"##
        ),
        Icon::Exit => format!(
            r##"<polyline fill="{color}" stroke="{color}" stroke-width="27" stroke-linecap="round" stroke-miterlimit="10" points="113.2,179.3 113.2,17.6 207.3,16.9 207.3,179.3 "/><path fill="{color}" stroke="{color}" stroke-width="27" stroke-linecap="round" stroke-linejoin="round" stroke-miterlimit="1" d="M252.5,179.3l-90,67.9c-1.3,1-3.2,1-4.6,0l-90.1-67.9H252.5z"/><path fill="{color}" d="M283.4,8c15.9,0,28.9,12.9,28.9,28.9V283c0,15.9-12.9,28.9-28.9,28.9H36.9C20.9,311.9,8,299,8,283V36.9C8,20.9,20.9,8,36.9,8H283.4 M283.4,0H36.9C16.5,0,0,16.5,0,36.9V283c0,20.4,16.5,36.9,36.9,36.9h246.6c20.4,0,36.9-16.5,36.9-36.9V36.9C320.3,16.5,303.8,0,283.4,0L283.4,0z"/>"##
        ),
    }
}

/// A standalone SVG document of the icon.
pub fn document(icon: Icon, color: &str) -> String {
    let (w, h) = view_box(icon);
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">{}</svg>"#, body(icon, color))
}

/// Black version for GPUI's monochrome SVG painting (tinted at paint time).
pub fn mask(icon: Icon) -> &'static [u8] {
    use std::sync::LazyLock;
    static LOOP: LazyLock<String> = LazyLock::new(|| document(Icon::Loop, "#000000"));
    static EXIT: LazyLock<String> = LazyLock::new(|| document(Icon::Exit, "#000000"));
    match icon {
        Icon::Loop => LOOP.as_bytes(),
        Icon::Exit => EXIT.as_bytes(),
    }
}
