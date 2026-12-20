//! Tabular (`GridView`) and hierarchical (`BrowserView`) OMG SysML v2 §8.2.3.26 renderers.

use crate::diagram::{view_filter_for_scope, ViewScope};
use crate::svg::SvgOptions;
use crate::{DiagramScene, ExportTheme};
use std::collections::BTreeMap;
use std::fmt::Write;
use syssur_model::DefinitionGraph;

#[derive(Clone, Debug)]
struct TabularRow {
    depth: usize,
    name: String,
    kind: String,
    details: String,
    doc: String,
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn md_escape(s: &str) -> String {
    s.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut it = s.chars();
    let collected: String = it.by_ref().take(max_chars).collect();
    if it.next().is_some() {
        format!("{collected}…")
    } else {
        collected
    }
}

fn collect_rows_from_graph(graph: &DefinitionGraph, scope: &ViewScope) -> Vec<TabularRow> {
    let filter = view_filter_for_scope(graph, scope);
    let scope_root = match scope {
        ViewScope::AdHocRoot(id) => Some(id.as_str()),
        ViewScope::SysmlView(_) | ViewScope::Workspace => None,
    };
    let matches_scope = |id: &syssur_model::ElementId| -> bool {
        if let Some(ref f) = filter {
            f.matches_element(id)
        } else if let Some(root) = scope_root {
            id.as_str() == root || id.as_str().starts_with(&format!("{root}::"))
        } else {
            true
        }
    };
    let depth_of = |id: &syssur_model::ElementId| -> usize {
        let base = id.as_str().matches("::").count();
        if let Some(root) = scope_root {
            base.saturating_sub(root.matches("::").count())
        } else {
            base
        }
    };

    let mut rows: Vec<(String, TabularRow)> = Vec::new();

    for pkg in graph.packages.values() {
        if !pkg.is_library && matches_scope(&pkg.id) {
            rows.push((
                pkg.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&pkg.id),
                    name: pkg.name.clone(),
                    kind: "package".to_string(),
                    details: String::new(),
                    doc: String::new(),
                },
            ));
        }
    }
    for pd in graph.part_defs.values() {
        if matches_scope(&pd.id) {
            let spec = if pd.specializes.is_empty() {
                String::new()
            } else {
                format!(
                    ":> {}",
                    pd.specializes
                        .iter()
                        .map(|s| s.short_name())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            rows.push((
                pd.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&pd.id),
                    name: pd.name.clone(),
                    kind: "part def".to_string(),
                    details: spec,
                    doc: pd.doc.clone().unwrap_or_default(),
                },
            ));
        }
    }
    for pu in graph.top_level_parts.values() {
        if matches_scope(&pu.id) {
            let ty = pu
                .type_def
                .as_ref()
                .map(|t| format!(": {}", t.short_name()))
                .unwrap_or_default();
            rows.push((
                pu.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&pu.id),
                    name: pu.name.clone(),
                    kind: "part".to_string(),
                    details: ty,
                    doc: String::new(),
                },
            ));
        }
    }
    for req in graph.requirements.values() {
        if matches_scope(&req.id) {
            let det = req
                .short_id
                .as_ref()
                .map(|sid| format!("<{sid}>"))
                .unwrap_or_default();
            rows.push((
                req.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&req.id),
                    name: req.name.clone(),
                    kind: if req.is_usage {
                        "requirement"
                    } else {
                        "requirement def"
                    }
                    .to_string(),
                    details: det,
                    doc: req.doc.clone().unwrap_or_default(),
                },
            ));
        }
    }
    for act in graph.actions.values() {
        if matches_scope(&act.id) {
            rows.push((
                act.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&act.id),
                    name: act.name.clone(),
                    kind: if act.is_def { "action def" } else { "action" }.to_string(),
                    details: act
                        .type_def
                        .as_ref()
                        .map(|t| format!(": {}", t.short_name()))
                        .unwrap_or_default(),
                    doc: act.doc.clone().unwrap_or_default(),
                },
            ));
        }
    }
    for st in graph.states.values() {
        if matches_scope(&st.id) {
            rows.push((
                st.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&st.id),
                    name: st.name.clone(),
                    kind: if st.is_def { "state def" } else { "state" }.to_string(),
                    details: String::new(),
                    doc: st.doc.clone().unwrap_or_default(),
                },
            ));
        }
    }
    for el in graph.generic_elements.values() {
        if matches_scope(&el.id) {
            rows.push((
                el.id.as_str().to_string(),
                TabularRow {
                    depth: depth_of(&el.id),
                    name: el.name.clone(),
                    kind: format!("{:?}", el.kind).to_ascii_lowercase(),
                    details: el
                        .type_ref
                        .as_ref()
                        .map(|t| format!(": {}", t.short_name()))
                        .unwrap_or_default(),
                    doc: el.doc.clone().unwrap_or_default(),
                },
            ));
        }
    }

    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, r)| r).collect()
}

fn collect_rows_from_scene(scene: &DiagramScene) -> Vec<TabularRow> {
    let parent_by_key: BTreeMap<String, String> = scene
        .input
        .nodes
        .iter()
        .filter_map(|n| {
            n.parent
                .as_ref()
                .map(|p| (n.path.canonical_key(), p.canonical_key()))
        })
        .collect();
    let depth_of = |key: &str| -> usize {
        let mut depth = 0usize;
        let mut cur = key.to_string();
        while let Some(parent) = parent_by_key.get(&cur) {
            if depth > 64 || parent == &cur {
                break;
            }
            depth += 1;
            cur = parent.clone();
        }
        depth
    };

    let mut rows: Vec<(String, TabularRow)> = scene
        .layout
        .nodes
        .iter()
        .map(|(k, node)| {
            let meta = scene.meta.get(k);
            let kind = meta
                .map(|m| m.stereotype.trim_matches(['«', '»']).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "element".to_string());
            let details = meta
                .and_then(|m| {
                    m.type_name
                        .as_deref()
                        .map(|t| format!(": {t}"))
                        .or_else(|| m.specializes.as_deref().map(|s| format!(":> {s}")))
                })
                .unwrap_or_default();
            let doc = meta.and_then(|m| m.doc.clone()).unwrap_or_default();
            (
                k.clone(),
                TabularRow {
                    depth: depth_of(k),
                    name: node.label.clone(),
                    kind,
                    details,
                    doc,
                },
            )
        })
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.into_iter().map(|(_, r)| r).collect()
}

fn render_grid_svg(title: &str, rows: &[TabularRow], opts: &SvgOptions) -> String {
    let (bg, hdr_bg, row_alt, fg, muted, border) = match opts.theme {
        ExportTheme::Light => (
            "#ffffff", "#eff6ff", "#f8fafc", "#0f172a", "#475569", "#cbd5e1",
        ),
        ExportTheme::Dark => (
            "#14181e", "#1e293b", "#1a222d", "#e2e8f0", "#94a3b8", "#334155",
        ),
    };
    let pad = opts.padding.max(12.0);
    let col_widths = [220.0_f32, 140.0, 180.0, 280.0];
    let table_w: f32 = col_widths.iter().sum();
    let row_h = 26.0_f32;
    let title_h = 34.0_f32;
    let total_w = table_w + pad * 2.0;
    let total_h = pad * 2.0 + title_h + row_h * (rows.len().max(1) as f32 + 1.0);

    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{total_w:.1}" height="{total_h:.1}" viewBox="0 0 {total_w:.1} {total_h:.1}">"#
    );
    let _ = writeln!(
        out,
        r#"  <style>text {{ font-family: "Ubuntu Light", "Ubuntu", sans-serif; }}</style>"#
    );
    let _ = writeln!(
        out,
        r#"  <rect x="0" y="0" width="{total_w:.1}" height="{total_h:.1}" fill="{bg}" />"#
    );
    let _ = writeln!(
        out,
        r#"  <text x="{pad:.1}" y="{:.1}" font-size="14" font-weight="bold" fill="{fg}">«grid view» {}</text>"#,
        pad + 18.0,
        xml_escape(title)
    );

    let y0 = pad + title_h;
    let _ = writeln!(
        out,
        r#"  <rect x="{pad:.1}" y="{y0:.1}" width="{table_w:.1}" height="{row_h:.1}" fill="{hdr_bg}" stroke="{border}" stroke-width="1" />"#
    );
    let headers = ["Name", "Kind", "Type / Spec", "Documentation"];
    let mut cx = pad;
    for (idx, hdr) in headers.iter().enumerate() {
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" font-weight="bold" fill="{fg}">{hdr}</text>"#,
            cx + 8.0,
            y0 + 17.0
        );
        if idx > 0 {
            let _ = writeln!(
                out,
                r#"  <line x1="{cx:.1}" y1="{y0:.1}" x2="{cx:.1}" y2="{:.1}" stroke="{border}" stroke-width="0.8" />"#,
                y0 + row_h
            );
        }
        cx += col_widths[idx];
    }

    if rows.is_empty() {
        let ry = y0 + row_h;
        let _ = writeln!(
            out,
            r#"  <rect x="{pad:.1}" y="{ry:.1}" width="{table_w:.1}" height="{row_h:.1}" fill="{bg}" stroke="{border}" stroke-width="0.8" />"#
        );
        let _ = writeln!(
            out,
            r#"  <text x="{:.1}" y="{:.1}" font-size="11" fill="{muted}">(no elements)</text>"#,
            pad + 8.0,
            ry + 17.0
        );
    } else {
        for (i, row) in rows.iter().enumerate() {
            let ry = y0 + row_h * (i + 1) as f32;
            let fill = if i % 2 == 1 { row_alt } else { bg };
            let _ = writeln!(
                out,
                r#"  <rect x="{pad:.1}" y="{ry:.1}" width="{table_w:.1}" height="{row_h:.1}" fill="{fill}" stroke="{border}" stroke-width="0.8" />"#
            );
            let cells = [
                truncate_chars(&row.name, 30),
                truncate_chars(&row.kind, 20),
                truncate_chars(&row.details, 26),
                truncate_chars(row.doc.trim(), 42),
            ];
            let mut x = pad;
            for (ci, val) in cells.iter().enumerate() {
                let col_fill = if ci == 0 { fg } else { muted };
                let _ = writeln!(
                    out,
                    r#"  <text x="{:.1}" y="{:.1}" font-size="11" fill="{col_fill}">{}</text>"#,
                    x + 8.0,
                    ry + 17.0,
                    xml_escape(val)
                );
                if ci > 0 {
                    let _ = writeln!(
                        out,
                        r#"  <line x1="{x:.1}" y1="{ry:.1}" x2="{x:.1}" y2="{:.1}" stroke="{border}" stroke-width="0.8" />"#,
                        ry + row_h
                    );
                }
                x += col_widths[ci];
            }
        }
    }

    out.push_str("</svg>\n");
    out
}

fn render_browser_svg(title: &str, rows: &[TabularRow], opts: &SvgOptions) -> String {
    let (bg, fg, muted, line_col, badge_bg) = match opts.theme {
        ExportTheme::Light => ("#ffffff", "#0f172a", "#475569", "#cbd5e1", "#eff6ff"),
        ExportTheme::Dark => ("#14181e", "#e2e8f0", "#94a3b8", "#334155", "#1e293b"),
    };
    let pad = opts.padding.max(12.0);
    let row_h = 24.0_f32;
    let title_h = 34.0_f32;
    let max_depth = rows.iter().map(|r| r.depth).max().unwrap_or(0);
    let total_w = (560.0 + max_depth as f32 * 20.0).max(560.0) + pad * 2.0;
    let total_h = pad * 2.0 + title_h + row_h * rows.len().max(1) as f32;

    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{total_w:.1}" height="{total_h:.1}" viewBox="0 0 {total_w:.1} {total_h:.1}">"#
    );
    let _ = writeln!(
        out,
        r#"  <style>text {{ font-family: "Ubuntu Light", "Ubuntu", sans-serif; }}</style>"#
    );
    let _ = writeln!(
        out,
        r#"  <rect x="0" y="0" width="{total_w:.1}" height="{total_h:.1}" fill="{bg}" />"#
    );
    let _ = writeln!(
        out,
        r#"  <text x="{pad:.1}" y="{:.1}" font-size="14" font-weight="bold" fill="{fg}">«browser view» {}</text>"#,
        pad + 18.0,
        xml_escape(title)
    );

    let y0 = pad + title_h;
    if rows.is_empty() {
        let _ = writeln!(
            out,
            r#"  <text x="{pad:.1}" y="{:.1}" font-size="11" fill="{muted}">(no elements)</text>"#,
            y0 + 16.0
        );
    } else {
        for (i, row) in rows.iter().enumerate() {
            let ry = y0 + row_h * i as f32;
            let indent = pad + row.depth as f32 * 20.0;
            if row.depth > 0 {
                let px = indent - 12.0;
                let _ = writeln!(
                    out,
                    r#"  <polyline points="{px:.1},{:.1} {px:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{line_col}" stroke-width="1" />"#,
                    ry - 6.0,
                    ry + 12.0,
                    indent - 3.0,
                    ry + 12.0
                );
            }
            let badge_w = (row.kind.chars().count() as f32 * 6.0 + 10.0).max(40.0);
            let _ = writeln!(
                out,
                r#"  <rect x="{indent:.1}" y="{:.1}" width="{badge_w:.1}" height="16.0" rx="3" fill="{badge_bg}" stroke="{line_col}" stroke-width="0.8" />"#,
                ry + 4.0
            );
            let _ = writeln!(
                out,
                r#"  <text x="{:.1}" y="{:.1}" font-size="9.5" fill="{muted}" text-anchor="middle">{}</text>"#,
                indent + badge_w * 0.5,
                ry + 15.0,
                xml_escape(&row.kind)
            );
            let label = if row.details.is_empty() {
                row.name.clone()
            } else {
                format!("{} {}", row.name, row.details)
            };
            let _ = writeln!(
                out,
                r#"  <text x="{:.1}" y="{:.1}" font-size="11.5" fill="{fg}">{}</text>"#,
                indent + badge_w + 8.0,
                ry + 15.5,
                xml_escape(&label)
            );
        }
    }

    out.push_str("</svg>\n");
    out
}

pub fn export_grid_svg(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    title: &str,
    opts: &SvgOptions,
) -> String {
    let rows = collect_rows_from_graph(graph, scope);
    render_grid_svg(title, &rows, opts)
}

pub fn export_browser_svg(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    title: &str,
    opts: &SvgOptions,
) -> String {
    let rows = collect_rows_from_graph(graph, scope);
    render_browser_svg(title, &rows, opts)
}

pub(crate) fn export_scene_grid_svg(scene: &DiagramScene, opts: &SvgOptions) -> String {
    let rows = collect_rows_from_scene(scene);
    render_grid_svg(&scene.title, &rows, opts)
}

pub(crate) fn export_scene_browser_svg(scene: &DiagramScene, opts: &SvgOptions) -> String {
    let rows = collect_rows_from_scene(scene);
    render_browser_svg(&scene.title, &rows, opts)
}

pub fn export_grid_markdown(graph: &DefinitionGraph, scope: &ViewScope, title: &str) -> String {
    let rows = collect_rows_from_graph(graph, scope);
    let mut out = format!(
        "# {title} (GridView)\n\n| Name | Kind | Type / Spec | Documentation |\n| --- | --- | --- | --- |\n"
    );
    for row in rows {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            md_escape(&row.name),
            md_escape(&row.kind),
            md_escape(&row.details),
            md_escape(row.doc.trim())
        );
    }
    out
}

pub fn export_browser_markdown(graph: &DefinitionGraph, scope: &ViewScope, title: &str) -> String {
    let rows = collect_rows_from_graph(graph, scope);
    let mut out = format!("# {title} (BrowserView)\n\n");
    for row in rows {
        let indent = "  ".repeat(row.depth);
        let det = if row.details.is_empty() {
            String::new()
        } else {
            format!(" {}", row.details)
        };
        let _ = writeln!(out, "{indent}- **{}** `«{}»`{det}", row.name, row.kind);
    }
    out
}
