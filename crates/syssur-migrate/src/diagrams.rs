//! Diagram & geometry extractors for Cameo / MagicDraw, Enterprise Architect,
//! and Eclipse Papyrus (`.notation`), normalized into `V1Diagram` records.

use crate::v1_ir::{V1Diagram, V1DiagramEdge, V1DiagramKind, V1DiagramNode};
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, HashMap, HashSet};

const XMI_NS: &str = "http://www.omg.org/spec/XMI/";
const XMI_21_NS: &str = "http://schema.omg.org/spec/XMI/";
const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

fn attr_any<'a>(node: Node<'a, 'a>, names: &[&str]) -> Option<&'a str> {
    for wanted in names {
        for attr in node.attributes() {
            let local = attr.name();
            let ns = attr.namespace().unwrap_or("");
            if let Some(short) = wanted.strip_prefix("xmi:") {
                if local == short
                    && (ns.starts_with(XMI_NS) || ns.starts_with(XMI_21_NS) || ns.is_empty())
                {
                    return Some(attr.value());
                }
            } else if let Some(short) = wanted.strip_prefix("xsi:") {
                if local == short && (ns == XSI_NS || ns.is_empty()) {
                    return Some(attr.value());
                }
            } else if local == *wanted && ns.is_empty() {
                return Some(attr.value());
            }
        }
    }
    None
}

fn extract_ref_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((_, frag)) = trimmed.split_once('#') {
        if !frag.is_empty() {
            return Some(frag.to_string());
        }
    }
    Some(trimmed.to_string())
}

fn child_text<'a>(node: Node<'a, 'a>, tag: &str) -> Option<&'a str> {
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)
        .and_then(|c| c.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn child_ref(node: Node<'_, '_>, tag: &str) -> Option<String> {
    if let Some(v) = attr_any(node, &[tag]).and_then(extract_ref_id) {
        return Some(v);
    }
    node.children()
        .find(|c| c.is_element() && c.tag_name().name() == tag)
        .and_then(|c| {
            attr_any(c, &["xmi:idref", "idref", "href", "value"])
                .and_then(extract_ref_id)
                .or_else(|| c.text().and_then(extract_ref_id))
        })
}

/// Extracts Cameo / MagicDraw diagrams serialized as `<mdElement elementClass="Diagram">`
/// or `<ownedDiagram>` / `<DiagramPresentationElement>` blocks inside XMI/`.mdzip`.
pub fn extract_cameo_diagrams(doc: &Document<'_>, out: &mut Vec<V1Diagram>) {
    let mut seen_ids: HashSet<String> = out.iter().map(|d| d.id.clone()).collect();
    let mut seq = 1usize;

    for node in doc.descendants().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        let is_cameo_diag = (tag == "mdElement"
            && attr_any(node, &["elementClass"]).is_some_and(|c| c == "Diagram"))
            || tag == "ownedDiagram"
            || (tag == "Diagram" && attr_any(node, &["xmi:id", "id"]).is_some());
        if !is_cameo_diag {
            continue;
        }

        let diag_id = attr_any(node, &["xmi:id", "id"])
            .map(str::to_string)
            .unwrap_or_else(|| {
                let id = format!("_cameo_diag_{seq}");
                seq += 1;
                id
            });
        if !seen_ids.insert(diag_id.clone()) {
            continue;
        }

        let name = attr_any(node, &["name"])
            .or_else(|| child_text(node, "name"))
            .unwrap_or("Diagram")
            .trim()
            .to_string();

        let type_raw = attr_any(node, &["type", "diagramType"])
            .or_else(|| child_text(node, "type"))
            .or_else(|| child_text(node, "diagramType"))
            .unwrap_or("");
        let kind = V1DiagramKind::from_tool_type(type_raw);

        // Find owning UML element (either explicit `ownerOfDiagram`/`owner` or nearest UML ancestor).
        let owner_id = child_ref(node, "ownerOfDiagram")
            .or_else(|| child_ref(node, "owner"))
            .or_else(|| {
                node.ancestors().skip(1).find_map(|anc| {
                    let atag = anc.tag_name().name();
                    if matches!(
                        atag,
                        "packagedElement" | "ownedBehavior" | "ownedMember" | "Model" | "Package"
                    ) {
                        attr_any(anc, &["xmi:id", "id"]).map(str::to_string)
                    } else {
                        None
                    }
                })
            });

        // First map presentation view xmi:id -> referenced UML element xmi:id
        let mut pres_to_el: HashMap<String, String> = HashMap::new();
        for desc in node.descendants().filter(|n| n.is_element()) {
            let dtag = desc.tag_name().name();
            if dtag != "mdElement" && !dtag.ends_with("View") {
                continue;
            }
            if let (Some(pid), Some(eid)) = (
                attr_any(desc, &["xmi:id", "id"]),
                child_ref(desc, "elementID").or_else(|| child_ref(desc, "element")),
            ) {
                pres_to_el.insert(pid.to_string(), eid);
            }
        }

        let mut nodes_by_el: BTreeMap<String, V1DiagramNode> = BTreeMap::new();
        let mut edges: Vec<V1DiagramEdge> = Vec::new();
        let mut seen_edges: HashSet<String> = HashSet::new();

        for desc in node.descendants().filter(|n| n.is_element()) {
            let dtag = desc.tag_name().name();
            if dtag != "mdElement" && !dtag.ends_with("View") {
                continue;
            }
            let eclass = attr_any(desc, &["elementClass"]).unwrap_or(dtag);
            if eclass == "Diagram" || eclass == "DiagramPresentationElement" {
                continue;
            }

            let Some(el_id) = child_ref(desc, "elementID").or_else(|| child_ref(desc, "element"))
            else {
                continue;
            };

            let is_path = is_cameo_path_class(eclass)
                || child_ref(desc, "linkFirstEndID").is_some()
                || child_ref(desc, "linkSecondEndID").is_some();

            if is_path {
                if !seen_edges.insert(el_id.clone()) {
                    continue;
                }
                let src_el = child_ref(desc, "linkFirstEndID")
                    .and_then(|pid| pres_to_el.get(&pid).cloned().or(Some(pid)));
                let dst_el = child_ref(desc, "linkSecondEndID")
                    .and_then(|pid| pres_to_el.get(&pid).cloned().or(Some(pid)));
                let waypoints = parse_cameo_breakpoints(desc);
                edges.push(V1DiagramEdge {
                    element_id: el_id,
                    source_element_id: src_el,
                    target_element_id: dst_el,
                    waypoints,
                });
            } else if let Some(geom_raw) =
                attr_any(desc, &["geometry"]).or_else(|| child_text(desc, "geometry"))
            {
                if let Some((x, y, w, h)) = parse_cameo_geometry(geom_raw) {
                    nodes_by_el.entry(el_id.clone()).or_insert(V1DiagramNode {
                        element_id: el_id,
                        x,
                        y,
                        w: (w > 1.0).then_some(w),
                        h: (h > 1.0).then_some(h),
                    });
                }
            }
        }

        if !nodes_by_el.is_empty() || !edges.is_empty() || !name.is_empty() {
            out.push(V1Diagram {
                id: diag_id,
                name,
                kind,
                owner_id,
                nodes: nodes_by_el.into_values().collect(),
                edges,
            });
        }
    }
}

fn is_cameo_path_class(eclass: &str) -> bool {
    let lower = eclass.to_ascii_lowercase();
    lower.contains("path")
        || lower.contains("link")
        || lower.contains("connector")
        || lower.contains("flow")
        || lower.contains("transition")
        || lower.contains("message")
        || lower.contains("generalization")
        || lower.contains("dependency")
        || lower.contains("association")
        || lower.contains("include")
        || lower.contains("extend")
}

fn parse_cameo_geometry(raw: &str) -> Option<(f32, f32, f32, f32)> {
    let nums: Vec<f32> = raw
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok())
        .collect();
    if nums.len() >= 4 {
        Some((nums[0], nums[1], nums[2].abs(), nums[3].abs()))
    } else if nums.len() >= 2 {
        Some((nums[0], nums[1], 0.0, 0.0))
    } else {
        None
    }
}

fn parse_cameo_breakpoints(node: Node<'_, '_>) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    for child in node.descendants().filter(|n| n.is_element()) {
        let tag = child.tag_name().name();
        if tag == "breakpoints" || tag == "point" || tag == "bendpoint" {
            if let (Some(xs), Some(ys)) = (attr_any(child, &["x"]), attr_any(child, &["y"])) {
                if let (Ok(x), Ok(y)) = (xs.parse::<f32>(), ys.parse::<f32>()) {
                    pts.push((x, y));
                    continue;
                }
            }
            if let Some(txt) = child.text() {
                for seg in txt.split(';') {
                    let nums: Vec<f32> = seg
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|s| !s.is_empty())
                        .filter_map(|s| s.parse::<f32>().ok())
                        .collect();
                    for &[x, y] in nums.as_chunks::<2>().0 {
                        pts.push((x, y));
                    }
                }
            }
        }
    }
    pts
}

/// Extracts Enterprise Architect diagrams from `<xmi:Extension extender="Enterprise Architect"><diagrams>`.
pub fn extract_ea_diagrams(doc: &Document<'_>, out: &mut Vec<V1Diagram>) {
    let mut seen_ids: HashSet<String> = out.iter().map(|d| d.id.clone()).collect();
    let mut seq = 1usize;

    for ext in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Extension")
    {
        let is_ea = attr_any(ext, &["extender"])
            .is_some_and(|e| e.to_ascii_lowercase().contains("enterprise architect"));
        if !is_ea {
            continue;
        }
        for diag in ext
            .descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == "diagram")
        {
            let diag_id = attr_any(diag, &["xmi:id", "id"])
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let id = format!("_ea_diag_{seq}");
                    seq += 1;
                    id
                });
            if !seen_ids.insert(diag_id.clone()) {
                continue;
            }

            let props = diag
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "properties");
            let name = props
                .and_then(|p| attr_any(p, &["name"]))
                .or_else(|| attr_any(diag, &["name"]))
                .unwrap_or("Diagram")
                .trim()
                .to_string();

            let style2 = diag
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "style2")
                .and_then(|s| attr_any(s, &["value"]))
                .unwrap_or("");
            let mdg_type = style2
                .split(';')
                .find_map(|kv| kv.strip_prefix("MDGDgm="))
                .unwrap_or("");
            let prop_type = props.and_then(|p| attr_any(p, &["type"])).unwrap_or("");
            let kind = if !mdg_type.is_empty() {
                V1DiagramKind::from_tool_type(mdg_type)
            } else {
                V1DiagramKind::from_tool_type(prop_type)
            };

            let model_node = diag
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "model");
            let owner_id = model_node.and_then(|m| {
                attr_any(m, &["owner", "parent", "package"]).and_then(extract_ref_id)
            });

            let mut nodes = Vec::new();
            let mut edges = Vec::new();

            if let Some(elems) = diag
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "elements")
            {
                for el in elems
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "element")
                {
                    let Some(subject) =
                        attr_any(el, &["subject", "xmi:idref"]).and_then(extract_ref_id)
                    else {
                        continue;
                    };
                    let geom = attr_any(el, &["geometry"]).unwrap_or("");
                    if let Some((x, y, w, h)) = parse_ea_geometry(geom) {
                        nodes.push(V1DiagramNode {
                            element_id: subject,
                            x,
                            y,
                            w: (w > 1.0).then_some(w),
                            h: (h > 1.0).then_some(h),
                        });
                    } else if geom.contains("PATH=") {
                        let wps = parse_ea_path(geom);
                        edges.push(V1DiagramEdge {
                            element_id: subject,
                            source_element_id: None,
                            target_element_id: None,
                            waypoints: wps,
                        });
                    }
                }
            }

            if !nodes.is_empty() || !edges.is_empty() {
                out.push(V1Diagram {
                    id: diag_id,
                    name,
                    kind,
                    owner_id,
                    nodes,
                    edges,
                });
            }
        }
    }
}

fn parse_ea_geometry(raw: &str) -> Option<(f32, f32, f32, f32)> {
    let mut left = None;
    let mut top = None;
    let mut right = None;
    let mut bottom = None;
    for part in raw.split(';') {
        if let Some((k, v)) = part.split_once('=') {
            let Ok(val) = v.trim().parse::<f32>() else {
                continue;
            };
            match k.trim() {
                "Left" => left = Some(val),
                "Top" => top = Some(val),
                "Right" => right = Some(val),
                "Bottom" => bottom = Some(val),
                _ => {}
            }
        }
    }
    let (l, t, r, b) = (left?, top?, right?, bottom?);
    // EA stores Top/Bottom as positive screen-Y in newer XMI or negative Y in older exports.
    let y_top = if t < 0.0 && b < 0.0 {
        (-t).min(-b)
    } else {
        t.min(b)
    };
    let h = (b - t).abs();
    let x_left = l.min(r);
    let w = (r - l).abs();
    Some((x_left, y_top, w, h))
}

fn parse_ea_path(raw: &str) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    for part in raw.split(';') {
        if let Some(path_val) = part.strip_prefix("PATH=") {
            for seg in path_val.split('$') {
                if let Some((xs, ys)) = seg.split_once(':') {
                    if let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>()) {
                        pts.push((x, y.abs()));
                    }
                }
            }
        }
    }
    pts
}

/// Extracts Eclipse Papyrus diagrams from a `.notation` XML document.
pub fn extract_papyrus_notation(
    xml_raw: &str,
    out: &mut Vec<V1Diagram>,
) -> Result<(), crate::MigrateError> {
    let xml = xml_raw.trim_start_matches('\u{feff}').trim();
    if !xml.starts_with('<') {
        return Err(crate::MigrateError::NotationError {
            message: "document is not XML".to_string(),
        });
    }
    let doc = Document::parse(xml).map_err(|e| crate::MigrateError::NotationError {
        message: e.to_string(),
    })?;
    let mut seen_ids: HashSet<String> = out.iter().map(|d| d.id.clone()).collect();
    let mut seq = 1usize;

    for diag in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Diagram")
    {
        let diag_id = attr_any(diag, &["xmi:id", "id"])
            .map(str::to_string)
            .unwrap_or_else(|| {
                let id = format!("_papyrus_diag_{seq}");
                seq += 1;
                id
            });
        if !seen_ids.insert(diag_id.clone()) {
            continue;
        }

        let name = attr_any(diag, &["name"])
            .unwrap_or("Diagram")
            .trim()
            .to_string();
        let type_raw = attr_any(diag, &["type"]).unwrap_or("");
        let kind = V1DiagramKind::from_tool_type(type_raw);
        let owner_id = child_ref(diag, "element");

        // Map notation view xmi:id -> referenced UML element xmi:id
        let mut view_to_el: HashMap<String, String> = HashMap::new();
        let mut nodes_by_el: BTreeMap<String, V1DiagramNode> = BTreeMap::new();

        walk_papyrus_children(diag, 0.0, 0.0, &mut view_to_el, &mut nodes_by_el);

        let mut edges = Vec::new();
        for edge in diag
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "edges")
        {
            let Some(el_id) = child_ref(edge, "element") else {
                continue;
            };
            let src_el = attr_any(edge, &["source"])
                .and_then(extract_ref_id)
                .and_then(|vid| view_to_el.get(&vid).cloned());
            let dst_el = attr_any(edge, &["target"])
                .and_then(extract_ref_id)
                .and_then(|vid| view_to_el.get(&vid).cloned());
            let waypoints = parse_papyrus_bendpoints(edge);
            edges.push(V1DiagramEdge {
                element_id: el_id,
                source_element_id: src_el,
                target_element_id: dst_el,
                waypoints,
            });
        }

        out.push(V1Diagram {
            id: diag_id,
            name,
            kind,
            owner_id,
            nodes: nodes_by_el.into_values().collect(),
            edges,
        });
    }
    Ok(())
}

fn walk_papyrus_children(
    parent: Node<'_, '_>,
    offset_x: f32,
    offset_y: f32,
    view_to_el: &mut HashMap<String, String>,
    nodes_by_el: &mut BTreeMap<String, V1DiagramNode>,
) {
    for child in parent
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "children")
    {
        let view_type = attr_any(child, &["type"]).unwrap_or("");
        let is_decoration = view_type.contains("Label")
            || view_type.contains("Compartment")
            || view_type.contains("Stereotype");

        let el_id = child_ref(child, "element");
        if let (Some(vid), Some(eid)) = (attr_any(child, &["xmi:id", "id"]), el_id.as_ref()) {
            view_to_el.insert(vid.to_string(), eid.clone());
        }

        let lc = child
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "layoutConstraint");
        let lx = lc
            .and_then(|c| attr_any(c, &["x"]))
            .and_then(|v| v.parse::<f32>().ok());
        let ly = lc
            .and_then(|c| attr_any(c, &["y"]))
            .and_then(|v| v.parse::<f32>().ok());
        let lw = lc
            .and_then(|c| attr_any(c, &["width"]))
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|&w| w > 1.0);
        let lh = lc
            .and_then(|c| attr_any(c, &["height"]))
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|&h| h > 1.0);

        let cur_x = offset_x + lx.unwrap_or(0.0);
        let cur_y = offset_y + ly.unwrap_or(0.0);

        if !is_decoration {
            if let (Some(eid), true) = (el_id, lx.is_some() || ly.is_some() || lw.is_some()) {
                nodes_by_el.entry(eid.clone()).or_insert(V1DiagramNode {
                    element_id: eid,
                    x: cur_x,
                    y: cur_y,
                    w: lw,
                    h: lh,
                });
            }
        }

        walk_papyrus_children(child, cur_x, cur_y, view_to_el, nodes_by_el);
    }
}

fn parse_papyrus_bendpoints(edge: Node<'_, '_>) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    let Some(bp) = edge
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "bendpoints")
    else {
        return pts;
    };
    let Some(raw) = attr_any(bp, &["points"]) else {
        return pts;
    };
    // Papyrus RelativeBendpoints format: "[sx, sy, tx, ty]$[sx2, sy2, tx2, ty2]"
    // Only keep explicit intermediate points if there are more than the 2 endpoint anchors.
    let segs: Vec<&str> = raw.split('$').collect();
    if segs.len() <= 2 {
        return pts;
    }
    for seg in &segs[1..segs.len() - 1] {
        let trimmed = seg.trim().trim_start_matches('[').trim_end_matches(']');
        let nums: Vec<f32> = trimmed
            .split(',')
            .filter_map(|s| s.trim().parse::<f32>().ok())
            .collect();
        if nums.len() >= 2 {
            pts.push((nums[0], nums[1]));
        }
    }
    pts
}
