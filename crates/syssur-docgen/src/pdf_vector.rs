//! Direct vector translator from `resvg::usvg::Tree` to native PDF 1.4 Form XObject
//! drawing operators (`m`, `l`, `c`, `h`, `rg`, `RG`, `w`, `d`, `f`, `f*`, `S`, `B`, `B*`).
//!
//! Produces 100% resolution-independent vector diagrams in PDF (SysML v2 views,
//! ISO 26262 FTA fault trees, and ISO 21434 CWE attack trees) with zero rasterization.

use std::fmt::Write as _;
use syssur_export::usvg;

pub(crate) struct PdfVectorForm {
    pub width: f32,
    pub height: f32,
    pub stream_bytes: Vec<u8>,
}

/// Converts an SVG string into a native PDF vector Form XObject content stream.
pub(crate) fn svg_to_pdf_vector_form(
    svg_source: &str,
    extra_font_bytes: Option<&[u8]>,
) -> Result<PdfVectorForm, String> {
    let tree = syssur_export::parse_svg_tree(svg_source, extra_font_bytes)?;
    let size = tree.size();
    let w = size.width().max(1.0);
    let h = size.height().max(1.0);

    let mut ops = String::with_capacity(8192);
    // Flip Y from SVG top-down (0..h) to PDF bottom-up (h..0) inside Form BBox [0 0 w h].
    let _ = writeln!(ops, "q 1 0 0 -1 0 {h:.3} cm");
    emit_group(tree.root(), &mut ops);
    ops.push_str("Q\n");

    Ok(PdfVectorForm {
        width: w,
        height: h,
        stream_bytes: ops.into_bytes(),
    })
}

fn emit_group(group: &usvg::Group, ops: &mut String) {
    let t = group.transform();
    let has_transform = !t.is_identity();
    if has_transform {
        let _ = writeln!(
            ops,
            "q {:.4} {:.4} {:.4} {:.4} {:.4} {:.4} cm",
            t.sx, t.ky, t.kx, t.sy, t.tx, t.ty
        );
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => emit_group(g, ops),
            usvg::Node::Path(p) => emit_path(p, ops),
            usvg::Node::Text(txt) => emit_group(txt.flattened(), ops),
            usvg::Node::Image(_) => {}
        }
    }
    if has_transform {
        ops.push_str("Q\n");
    }
}

fn emit_path(path: &usvg::Path, ops: &mut String) {
    if !path.is_visible() {
        return;
    }
    let fill_color = path.fill().and_then(|f| match f.paint() {
        usvg::Paint::Color(c) => Some((c, f.rule())),
        _ => None,
    });
    let stroke_info = path.stroke().and_then(|s| match s.paint() {
        usvg::Paint::Color(c) => Some((c, s)),
        _ => None,
    });
    if fill_color.is_none() && stroke_info.is_none() {
        return;
    }

    ops.push_str("q\n");
    if let Some((c, _)) = fill_color {
        let _ = writeln!(
            ops,
            "{:.4} {:.4} {:.4} rg",
            f32::from(c.red) / 255.0,
            f32::from(c.green) / 255.0,
            f32::from(c.blue) / 255.0
        );
    }
    if let Some((c, st)) = stroke_info {
        let _ = writeln!(
            ops,
            "{:.4} {:.4} {:.4} RG {:.3} w",
            f32::from(c.red) / 255.0,
            f32::from(c.green) / 255.0,
            f32::from(c.blue) / 255.0,
            st.width().get()
        );
        let cap = match st.linecap() {
            usvg::LineCap::Butt => 0,
            usvg::LineCap::Round => 1,
            usvg::LineCap::Square => 2,
        };
        let join = match st.linejoin() {
            usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => 0,
            usvg::LineJoin::Round => 1,
            usvg::LineJoin::Bevel => 2,
        };
        let _ = writeln!(ops, "{cap} J {join} j");
        if let Some(da) = st.dasharray() {
            if !da.is_empty() {
                ops.push('[');
                for (i, d) in da.iter().enumerate() {
                    if i > 0 {
                        ops.push(' ');
                    }
                    let _ = write!(ops, "{d:.2}");
                }
                let _ = writeln!(ops, "] {:.2} d", st.dashoffset());
            }
        }
    }

    // Emit path geometry segments (elevating QuadTo to exact CubicTo for PDF)
    let mut cur_x = 0.0f32;
    let mut cur_y = 0.0f32;
    let mut has_segments = false;
    for seg in path.data().segments() {
        has_segments = true;
        match seg {
            usvg::tiny_skia_path::PathSegment::MoveTo(p) => {
                let _ = writeln!(ops, "{:.3} {:.3} m", p.x, p.y);
                cur_x = p.x;
                cur_y = p.y;
            }
            usvg::tiny_skia_path::PathSegment::LineTo(p) => {
                let _ = writeln!(ops, "{:.3} {:.3} l", p.x, p.y);
                cur_x = p.x;
                cur_y = p.y;
            }
            usvg::tiny_skia_path::PathSegment::QuadTo(q, p) => {
                let c1x = cur_x + (2.0 / 3.0) * (q.x - cur_x);
                let c1y = cur_y + (2.0 / 3.0) * (q.y - cur_y);
                let c2x = p.x + (2.0 / 3.0) * (q.x - p.x);
                let c2y = p.y + (2.0 / 3.0) * (q.y - p.y);
                let _ = writeln!(
                    ops,
                    "{c1x:.3} {c1y:.3} {c2x:.3} {c2y:.3} {:.3} {:.3} c",
                    p.x, p.y
                );
                cur_x = p.x;
                cur_y = p.y;
            }
            usvg::tiny_skia_path::PathSegment::CubicTo(c1, c2, p) => {
                let _ = writeln!(
                    ops,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                    c1.x, c1.y, c2.x, c2.y, p.x, p.y
                );
                cur_x = p.x;
                cur_y = p.y;
            }
            usvg::tiny_skia_path::PathSegment::Close => {
                ops.push_str("h\n");
            }
        }
    }

    if has_segments {
        let paint_op = match (fill_color, stroke_info) {
            (Some((_, usvg::FillRule::EvenOdd)), Some(_)) => "B*",
            (Some((_, usvg::FillRule::NonZero)), Some(_)) => "B",
            (Some((_, usvg::FillRule::EvenOdd)), None) => "f*",
            (Some((_, usvg::FillRule::NonZero)), None) => "f",
            (None, Some(_)) => "S",
            (None, None) => "n",
        };
        let _ = writeln!(ops, "{paint_op}");
    }
    ops.push_str("Q\n");
}
