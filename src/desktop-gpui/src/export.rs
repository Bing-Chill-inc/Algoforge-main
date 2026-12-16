//! Exports: SVG from the shared scene, PNG/JPG through resvg, PDF (one page per
//! plan, embedding a JPEG rendering).

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use crate::geometry::{Measure, Rect};
use crate::icons;
use crate::model::{Document, NodeId, PlanId};
use crate::scene::{Align, Paint, SceneOptions, Shape, TextStyle, plan_shapes_filtered, shapes_bounds};
use crate::theme::{Theme, css};

/// CSS pixels per vw unit in exported files (before `renderScale`).
pub const PX_PER_UNIT: f64 = 16.0;
/// `preferences.renderScale`.
pub const RENDER_SCALE: f64 = 4.0;
const MARGIN: f64 = 1.0;
const LINE_HEIGHT: f64 = 1.2;
const FONT_FAMILY: &str = "Helvetica, Arial, sans-serif";

fn color(theme: &Theme, p: Paint) -> String {
    css(match p {
        Paint::Fg => theme.fg,
        Paint::Bg => theme.bg,
        Paint::Title => theme.title,
        Paint::Good => theme.good,
        Paint::Error => theme.error,
        Paint::Warning => theme.warning,
    })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Greedy word wrap of `text` into lines no wider than `width`.
pub fn wrap(text: &str, size: f64, width: f64, m: &dyn Measure) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if !line.is_empty() && m.text_width(&candidate, size) > width {
                lines.push(std::mem::take(&mut line));
                line = word.to_owned();
            } else {
                line = candidate;
            }
            // Break words longer than the line.
            while m.text_width(&line, size) > width && line.chars().count() > 1 {
                let mut cut = line.chars().count() - 1;
                while cut > 1 && m.text_width(&line.chars().take(cut).collect::<String>(), size) > width {
                    cut -= 1;
                }
                let head: String = line.chars().take(cut).collect();
                let tail: String = line.chars().skip(cut).collect();
                lines.push(head);
                line = tail;
            }
        }
        lines.push(line);
    }
    lines
}

/// Font size and lines for a text box, shrinking like `adjustFontSize`.
pub fn fit_text(text: &str, r: Rect, style: &TextStyle, m: &dyn Measure) -> (f64, Vec<String>) {
    let fits = |size: f64, lines: &[String]| {
        lines.len() as f64 * size * LINE_HEIGHT <= r.h + 1e-6 && lines.iter().all(|l| m.text_width(l, size) <= r.w + 1e-6)
    };
    let layout = |size: f64| if style.wrap { wrap(text, size, r.w, m) } else { text.split('\n').map(str::to_owned).collect() };
    let mut size = style.size;
    let mut lines = layout(size);
    if let Some(min) = style.autofit_min {
        let min = style.size * min;
        while !fits(size, &lines) && size - 0.05 >= min - 1e-9 {
            size -= 0.05;
            lines = layout(size);
        }
    }
    (size, lines)
}

/// An SVG document of shapes, cropped to their bounds.
pub fn shapes_svg(shapes: &[Shape], theme: &Theme, m: &dyn Measure, background: Option<&str>) -> Option<String> {
    let b = shapes_bounds(shapes)?;
    let (x0, y0) = (b.x - MARGIN, b.y - MARGIN);
    let (w, h) = (b.w + 2.0 * MARGIN, b.h + 2.0 * MARGIN);
    let mut out = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" viewBox="{x0} {y0} {w} {h}">"#,
        w * PX_PER_UNIT,
        h * PX_PER_UNIT
    );
    if let Some(bg) = background {
        out.push_str(&format!(r#"<rect x="{x0}" y="{y0}" width="{w}" height="{h}" fill="{bg}"/>"#));
    }
    let paint_attr = |fill: &Option<Paint>, stroke: &Option<(Paint, f64)>| {
        let mut s = format!(r#"fill="{}""#, fill.map_or("none".into(), |p| color(theme, p)));
        if let Some((p, width)) = stroke {
            s.push_str(&format!(r#" stroke="{}" stroke-width="{width}""#, color(theme, *p)));
        }
        s
    };
    for shape in shapes {
        match shape {
            Shape::Rect { r, fill, stroke } => out.push_str(&format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" {}/>"#,
                r.x,
                r.y,
                r.w,
                r.h,
                paint_attr(fill, stroke)
            )),
            Shape::Polygon { points, fill, stroke } => out.push_str(&format!(
                r#"<polygon points="{}" {}/>"#,
                points.iter().map(|p| format!("{},{}", p.x, p.y)).collect::<Vec<_>>().join(" "),
                paint_attr(fill, stroke)
            )),
            Shape::Line { points, width, paint } => out.push_str(&format!(
                r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{width}" stroke-linecap="square" stroke-linejoin="round"/>"#,
                points.iter().map(|p| format!("{},{}", p.x, p.y)).collect::<Vec<_>>().join(" "),
                color(theme, *paint)
            )),
            Shape::Icon { r, icon, paint } => {
                let (vw, vh) = icons::view_box(*icon);
                out.push_str(&format!(
                    r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="0 0 {vw} {vh}">{}</svg>"#,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    icons::body(*icon, &color(theme, *paint))
                ));
            }
            Shape::Text { r, text, style, paint } => {
                let (size, lines) = fit_text(text, *r, style, m);
                let total = lines.len() as f64 * size * LINE_HEIGHT;
                let top = r.y + (r.h - total) / 2.0;
                let (anchor, x) = match style.align {
                    Align::Left => ("start", r.x),
                    Align::Center => ("middle", r.x + r.w / 2.0),
                    Align::Right => ("end", r.right()),
                };
                for (i, line) in lines.iter().enumerate() {
                    let baseline = top + size * LINE_HEIGHT * i as f64 + size * (LINE_HEIGHT / 2.0 + 0.35);
                    out.push_str(&format!(
                        r#"<text x="{x}" y="{baseline}" font-family="{FONT_FAMILY}" font-size="{size}" text-anchor="{anchor}" fill="{}" xml:space="preserve">{}</text>"#,
                        color(theme, *paint),
                        escape(line)
                    ));
                }
            }
        }
    }
    out.push_str("</svg>");
    Some(out)
}

/// SVG of a plan (or of `only` within it).
pub fn plan_svg(
    doc: &Document,
    plan: PlanId,
    m: &dyn Measure,
    theme: &Theme,
    only: Option<&HashSet<NodeId>>,
    background: Option<&str>,
) -> Option<String> {
    let info_width = |id: NodeId, slot| {
        let text = crate::scene::slot_text(doc, id, slot).unwrap_or_default();
        let r = crate::scene::slots(doc, id).into_iter().find(|(s, _)| *s == slot).map(|(_, r)| r).unwrap_or_default();
        let (size, lines) = fit_text(&text, r, &crate::scene::text_style(slot), m);
        lines.iter().map(|l| m.text_width(l, size)).fold(0.0, f64::max)
    };
    let opts = SceneOptions { field_text: true, info_width: &info_width };
    let shapes = plan_shapes_filtered(doc, plan, m, &opts, only);
    shapes_svg(&shapes, theme, m, background)
}

static FONTS: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    Arc::new(db)
});

/// Render an SVG to RGBA pixels at `scale`.
pub fn rasterize(svg: &str, scale: f64) -> Result<resvg::tiny_skia::Pixmap, String> {
    let opt = resvg::usvg::Options { fontdb: FONTS.clone(), ..Default::default() };
    let tree = resvg::usvg::Tree::from_str(svg, &opt).map_err(|e| e.to_string())?;
    let size = tree.size();
    let w = (size.width() as f64 * scale).ceil().max(1.0) as u32;
    let h = (size.height() as f64 * scale).ceil().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).ok_or("Image trop grande.")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale as f32, scale as f32), &mut pixmap.as_mut());
    Ok(pixmap)
}

fn to_rgba_image(pixmap: &resvg::tiny_skia::Pixmap) -> image::RgbaImage {
    // tiny-skia stores premultiplied alpha.
    let mut img = image::RgbaImage::new(pixmap.width(), pixmap.height());
    for (dst, src) in img.pixels_mut().zip(pixmap.pixels()) {
        let c = src.demultiply();
        *dst = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

pub fn png(svg: &str, scale: f64) -> Result<Vec<u8>, String> {
    let pixmap = rasterize(svg, scale)?;
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// JPEG on a white background (`createBitmapImageFromSvg("jpeg")`).
pub fn jpeg(svg: &str, scale: f64) -> Result<(Vec<u8>, u32, u32), String> {
    let pixmap = rasterize(svg, scale)?;
    let rgba = to_rgba_image(&pixmap);
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = src[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        *dst = image::Rgb([mix(src[0]), mix(src[1]), mix(src[2])]);
    }
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
    rgb.write_with_encoder(encoder).map_err(|e| e.to_string())?;
    Ok((out, rgb.width(), rgb.height()))
}

/// A PDF with one page per JPEG image, each page sized to its image
/// (`width`/`height` in points).
pub fn pdf(pages: &[(Vec<u8>, u32, u32, f64, f64)]) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let n = pages.len();
    // Object ids: 1 catalog, 2 pages, then per page: page, content, image.
    let page_id = |i: usize| 3 + i * 3;
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        out.extend_from_slice(body);
    };
    obj(&mut out, &mut offsets, b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_id(i))).collect();
    obj(
        &mut out,
        &mut offsets,
        format!("2 0 obj\n<< /Type /Pages /Kids [{}] /Count {n} >>\nendobj\n", kids.join(" ")).as_bytes(),
    );
    for (i, (jpg, iw, ih, pw, ph)) in pages.iter().enumerate() {
        let (p, c, im) = (page_id(i), page_id(i) + 1, page_id(i) + 2);
        obj(
            &mut out,
            &mut offsets,
            format!(
                "{p} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {im} 0 R >> >> /Contents {c} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let content = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im0 Do Q");
        obj(
            &mut out,
            &mut offsets,
            format!("{c} 0 obj\n<< /Length {} >>\nstream\n{content}\nendstream\nendobj\n", content.len()).as_bytes(),
        );
        let mut body = format!(
            "{im} 0 obj\n<< /Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpg.len()
        )
        .into_bytes();
        body.extend_from_slice(jpg);
        body.extend_from_slice(b"\nendstream\nendobj\n");
        obj(&mut out, &mut offsets, &body);
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1).as_bytes());
    for o in &offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1).as_bytes(),
    );
    out
}

/// Plans in export order: the main plan, then sub-plans.
pub fn export_plans(doc: &Document) -> Vec<PlanId> {
    let mut plans: Vec<PlanId> = doc.plan_ids().filter(|p| !doc.plan_elements(*p).is_empty()).collect();
    plans.sort();
    plans
}

/// PDF of every plan (the original prints the page).
pub fn document_pdf(doc: &Document, m: &dyn Measure, theme: &Theme) -> Result<Vec<u8>, String> {
    let mut pages = Vec::new();
    for plan in export_plans(doc) {
        let Some(svg) = plan_svg(doc, plan, m, theme, None, Some("#ffffff")) else { continue };
        let (jpg, w, h) = jpeg(&svg, 2.0)?;
        // 16 px per unit at 96 dpi → 12 pt per unit.
        pages.push((jpg, w, h, w as f64 * 0.375, h as f64 * 0.375));
    }
    if pages.is_empty() {
        return Err("L'algorithme est vide.".into());
    }
    Ok(pdf(&pages))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::ApproxMeasure;
    use crate::model::{MAIN_PLAN, format::parse_document_text};

    #[test]
    fn exports_library_algorithm() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../front-editeur/src/Bibliotheque")
            .read_dir()
            .unwrap()
            .flatten()
            .flat_map(|c| c.path().read_dir().into_iter().flatten().flatten())
            .map(|s| s.path().join("algo.json"))
            .find(|p| p.exists())
            .unwrap();
        let doc = Document::from_json(&parse_document_text(&std::fs::read_to_string(path).unwrap()).unwrap());
        let theme = crate::theme::by_name("Pacifique");
        let svg = plan_svg(&doc, MAIN_PLAN, &ApproxMeasure, &theme, None, None).unwrap();
        assert!(svg.starts_with("<svg"));
        let png = png(&svg, 1.0).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let pdf = document_pdf(&doc, &ApproxMeasure, &theme).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
    }

    #[test]
    fn wraps_text() {
        let lines = wrap("un deux trois quatre", 1.0, 6.0, &ApproxMeasure);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| ApproxMeasure.text_width(l, 1.0) <= 6.0));
    }
}
