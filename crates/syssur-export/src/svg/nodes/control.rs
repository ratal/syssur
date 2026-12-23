use super::*;

pub(super) fn render_control_node(
    out: &mut String,
    node: &PositionedNode,
    r: Rect2,
    fill: &'static str,
    direction: LayoutDirection,
    pal: &Palette,
) {
    match node.shape {
        NodeShape::StartCircle => {
            let rad = (r.w.min(r.h) * 0.42).max(6.0);
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{rad:.1}" fill="{}" />"#,
                pal.ctrl_fg
            );
        }
        NodeShape::DoneBullseye => {
            let rad = (r.w.min(r.h) * 0.44).max(7.0);
            let inner = rad * 0.56;
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{rad:.1}" fill="none" stroke="{fg}" stroke-width="2" />"#,
                fg = pal.ctrl_fg
            );
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{inner:.1}" fill="{fg}" />"#,
                fg = pal.ctrl_fg
            );
        }
        NodeShape::ForkJoinBar => {
            let (bx, by, bw, bh) = if direction == LayoutDirection::TopToBottom {
                (r.x, r.y + r.h * 0.5 - 3.5, r.w, 7.0)
            } else {
                (r.x + r.w * 0.5 - 3.5, r.y, 7.0, r.h)
            };
            let _ = writeln!(
                out,
                r#"    <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="2" fill="{}" />"#,
                pal.ctrl_fg
            );
            svg_text(
                out,
                bx + bw + 6.0,
                by - 2.0,
                SvgTextStyle::normal(10.5, pal.muted, "start"),
                &node.label,
            );
        }
        NodeShape::DecideDiamond | NodeShape::MergeDiamond => {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <polygon points="{cx:.1},{top:.1} {right:.1},{cy:.1} {cx:.1},{bot:.1} {left:.1},{cy:.1}" fill="{fill}" stroke="{}" stroke-width="1.5" />"#,
                pal.border,
                top = r.y,
                right = r.x + r.w,
                bot = r.y + r.h,
                left = r.x
            );
            let lbl = if node.shape == NodeShape::DecideDiamond {
                "◇"
            } else {
                "M"
            };
            svg_text(
                out,
                cx,
                cy - 6.0,
                SvgTextStyle::bold(11.0, pal.title, "middle"),
                lbl,
            );
        }
        NodeShape::TerminateCross => {
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{fg}" stroke-width="2.2" />"#,
                r.x + 4.0,
                r.y + 4.0,
                r.x + r.w - 4.0,
                r.y + r.h - 4.0,
                fg = pal.ctrl_fg
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{fg}" stroke-width="2.2" />"#,
                r.x + r.w - 4.0,
                r.y + 4.0,
                r.x + 4.0,
                r.y + r.h - 4.0,
                fg = pal.ctrl_fg
            );
        }
        _ => {}
    }
}
