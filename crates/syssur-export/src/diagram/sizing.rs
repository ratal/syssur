use syssur_layout::{LayoutPortSpec, NodeShape};
use syssur_model::{FeatureOrigin, PortDirection};

pub const MAX_VISIBLE_BLOCK_ATTRS: usize = 8;
pub const MAX_VISIBLE_SECTION_LINES: usize = 14;
pub const PART_SECTION_HEADER_H: f32 = 14.0;
pub const PART_SECTION_ROW_H: f32 = 14.5;
pub const PART_NAME_COMP_H: f32 = 38.0;
pub const PART_NAME_COMP_SUB_H: f32 = 52.0;
pub const PART_ATTR_HEADER_H: f32 = 18.0;
pub const PART_ATTR_ROW_H: f32 = 15.0;
pub const PART_PARTS_DIV_PAD: f32 = 6.0;
pub const PART_PARTS_HEADER_CLEARANCE: f32 = 26.0;
pub const PACKAGE_TAB_H: f32 = 22.0;
pub const PACKAGE_CONTAINER_HEADER_H: f32 = 34.0;

pub fn fit_action_box_size(
    label: &str,
    type_name: Option<&str>,
    stereotype: &str,
    ports: &[LayoutPortSpec],
    has_children: bool,
) -> (f32, f32) {
    let header_len = label.chars().count() + type_name.map_or(0, |t| t.chars().count() + 3);
    let text_len = header_len.max(stereotype.chars().count());
    let min_w = if type_name.is_some() || !ports.is_empty() {
        170.0
    } else {
        130.0
    };
    let width = (text_len as f32 * 7.8 + 34.0).clamp(min_w, 420.0);
    let in_count = ports
        .iter()
        .filter(|p| p.direction != PortDirection::Out)
        .count();
    let out_count = ports
        .iter()
        .filter(|p| p.direction == PortDirection::Out)
        .count();
    let max_side = in_count.max(out_count);
    let pin_h = if max_side > 0 {
        44.0 + (max_side as f32) * 22.0
    } else {
        48.0
    };
    let height = if has_children { 86.0 } else { pin_h.max(48.0) };
    (width, height)
}

pub struct PartBlockSizing<'a> {
    pub stereotype: &'a str,
    pub label: &'a str,
    pub type_name: Option<&'a str>,
    pub specializes: Option<&'a str>,
    pub multiplicity: Option<u32>,
    pub origin: &'a FeatureOrigin,
    pub attributes: &'a [String],
    pub port_count: usize,
}

pub fn fit_part_block_size(spec: &PartBlockSizing<'_>) -> (f32, f32) {
    let PartBlockSizing {
        stereotype,
        label,
        type_name,
        specializes,
        multiplicity,
        origin,
        attributes,
        port_count,
    } = *spec;
    let stereo_w = stereotype.chars().count() as f32 * 6.8 + 26.0;
    let inh_len = usize::from(matches!(origin, FeatureOrigin::Inherited(_)));
    let suffix_len = specializes.map_or_else(
        || type_name.map_or(0, |tn| 3 + tn.chars().count()),
        |sp| 4 + sp.chars().count(),
    ) + multiplicity.map_or(0, |m| 3 + m.to_string().len());
    let title_w = (inh_len + label.chars().count() + suffix_len) as f32 * 8.2 + 28.0;
    let origin_sub_len = match origin {
        FeatureOrigin::Subsetted(t) => 8 + t.short_name().chars().count(),
        FeatureOrigin::Redefined(t) => 10 + t.short_name().chars().count(),
        _ => 0,
    };
    let origin_w = if origin_sub_len > 0 {
        origin_sub_len as f32 * 6.8 + 26.0
    } else {
        0.0
    };
    let has_sections = attributes.iter().any(|a| a.starts_with("## "));
    let max_lines = if has_sections {
        MAX_VISIBLE_SECTION_LINES
    } else {
        MAX_VISIBLE_BLOCK_ATTRS
    };
    let attr_w = attributes
        .iter()
        .take(max_lines)
        .map(|a| {
            let txt = a.strip_prefix("## ").unwrap_or(a.as_str());
            txt.chars().count() as f32 * 7.4 + 26.0
        })
        .fold(0.0_f32, f32::max);
    let port_w = 120.0 + (port_count.saturating_sub(2) as f32) * 24.0;
    let width = stereo_w
        .max(title_w)
        .max(origin_w)
        .max(attr_w)
        .max(port_w)
        .clamp(124.0, 480.0);

    let name_comp_h = if origin_sub_len > 0 {
        PART_NAME_COMP_SUB_H
    } else {
        PART_NAME_COMP_H
    };
    let attrs_comp_h = if attributes.is_empty() {
        4.0
    } else if has_sections {
        let mut h = 5.0_f32;
        for (idx, item) in attributes
            .iter()
            .take(MAX_VISIBLE_SECTION_LINES)
            .enumerate()
        {
            if item.starts_with("## ") {
                if idx > 0 {
                    h += 3.0;
                }
                h += PART_SECTION_HEADER_H;
            } else {
                h += PART_SECTION_ROW_H;
            }
        }
        h + 8.0
    } else {
        let shown_attrs = attributes.len().min(MAX_VISIBLE_BLOCK_ATTRS);
        let extra_more_row = usize::from(attributes.len() > MAX_VISIBLE_BLOCK_ATTRS);
        20.0 + (shown_attrs + extra_more_row) as f32 * PART_ATTR_ROW_H + 8.0
    };
    let port_pad = (port_count.saturating_sub(2) as f32) * 8.0;
    let height = (name_comp_h + attrs_comp_h + port_pad).max(46.0);
    (width, height)
}

pub fn part_block_container_top_inset(origin: &FeatureOrigin, attributes: &[String]) -> f32 {
    let name_comp_h = match origin {
        FeatureOrigin::Subsetted(_) | FeatureOrigin::Redefined(_) => PART_NAME_COMP_SUB_H,
        _ => PART_NAME_COMP_H,
    };
    if attributes.is_empty() {
        return (name_comp_h + 12.0).max(44.0);
    }
    if attributes.iter().any(|a| a.starts_with("## ")) {
        let mut h = 5.0_f32;
        for (idx, item) in attributes
            .iter()
            .take(MAX_VISIBLE_SECTION_LINES)
            .enumerate()
        {
            if item.starts_with("## ") {
                if idx > 0 {
                    h += 3.0;
                }
                h += PART_SECTION_HEADER_H;
            } else {
                h += PART_SECTION_ROW_H;
            }
        }
        return name_comp_h + h + PART_PARTS_DIV_PAD + PART_PARTS_HEADER_CLEARANCE;
    }
    let shown = attributes.len().min(MAX_VISIBLE_BLOCK_ATTRS);
    let extra_more_row = usize::from(attributes.len() > MAX_VISIBLE_BLOCK_ATTRS);
    name_comp_h
        + PART_ATTR_HEADER_H
        + (shown + extra_more_row) as f32 * PART_ATTR_ROW_H
        + PART_PARTS_DIV_PAD
        + PART_PARTS_HEADER_CLEARANCE
}

pub fn fit_requirement_card_size(
    stereo: &str,
    short_id: Option<&str>,
    label: &str,
    type_name: Option<&str>,
    attrs: &[String],
    doc: Option<&str>,
) -> (f32, f32) {
    let doc = doc.map(str::trim).filter(|s| !s.is_empty());
    let stereo_w = stereo.chars().count() as f32 * 7.0 + 20.0;
    let title_len = short_id.map_or(0, |s| s.chars().count() + 3)
        + label.chars().count()
        + type_name.map_or(0, |t| t.chars().count() + 3);
    let title_w = title_len as f32 * 8.2 + 24.0;
    let doc_w = doc.map_or(0.0, |d| {
        let len = d.chars().count().min(38);
        len as f32 * 6.4 + 22.0
    });
    let attr_w = attrs
        .iter()
        .take(16)
        .map(|a| {
            let txt = a.strip_prefix("## ").unwrap_or(a.as_str());
            txt.chars().count() as f32 * 6.5 + 22.0
        })
        .fold(0.0f32, f32::max);
    let width = stereo_w
        .max(title_w)
        .max(doc_w)
        .max(attr_w)
        .clamp(210.0, 360.0);
    let attr_h = if attrs.is_empty() {
        0.0
    } else {
        let mut h = 5.0_f32;
        for (idx, item) in attrs.iter().take(16).enumerate() {
            if item.starts_with("## ") {
                if idx > 0 {
                    h += 3.0;
                }
                h += 12.5;
            } else {
                h += 14.5;
            }
        }
        if attrs.len() > 16 {
            h += 14.5;
        }
        h + 7.0
    };
    let doc_h = if let Some(d) = doc {
        let chars_per_line = ((width - 20.0) / 6.1).max(20.0);
        let lines = ((d.chars().count() as f32 / chars_per_line).ceil() as usize).clamp(1, 5);
        16.5 + lines as f32 * 14.5 + 5.0
    } else {
        0.0
    };
    let height = if attr_h > 0.0 || doc_h > 0.0 {
        38.0 + doc_h + attr_h + 4.0
    } else {
        44.0
    };
    (width, height)
}

pub fn fit_labeled_box_size(
    prefix: &str,
    label: &str,
    has_children: bool,
    min_w: f32,
) -> (f32, f32) {
    let text_len = prefix.chars().count() + label.chars().count();
    let width = (text_len as f32 * 8.0 + 28.0).clamp(min_w, 420.0);
    let height = if has_children { 86.0 } else { 44.0 };
    (width, height)
}

pub fn fit_generic_element_size(
    stereo: &str,
    label: &str,
    type_name: Option<&str>,
    shape: NodeShape,
    has_doc: bool,
) -> (f32, f32) {
    let stereo_w = stereo.chars().count() as f32 * 7.0 + 22.0;
    let title_len = label.chars().count() + type_name.map_or(0, |t| t.chars().count() + 3);
    let pad = if shape == NodeShape::CaseOval {
        36.0
    } else {
        22.0
    };
    let width = stereo_w
        .max(title_len as f32 * 8.0 + pad)
        .clamp(130.0, 420.0);
    let height = if has_doc { 62.0 } else { 46.0 };
    (width, height)
}

pub fn fit_comment_note_size(
    stereo: &str,
    header_line: Option<&str>,
    extra_lines: &[String],
    body: Option<&str>,
) -> (f32, f32) {
    let fold_pad = 22.0;
    let stereo_w = if stereo.is_empty() {
        0.0
    } else {
        stereo.chars().count() as f32 * 7.0 + fold_pad + 18.0
    };
    let header_w = header_line
        .filter(|s| !s.is_empty())
        .map_or(0.0, |h| h.chars().count() as f32 * 7.5 + fold_pad + 18.0);
    let extra_w = extra_lines
        .iter()
        .filter(|s| !s.is_empty())
        .map(|e| e.chars().count() as f32 * 6.8 + fold_pad + 16.0)
        .fold(0.0f32, f32::max);
    let body_longest = body
        .map(|b| {
            b.lines()
                .map(|l| l.chars().count())
                .max()
                .unwrap_or(0)
                .min(42)
        })
        .unwrap_or(0);
    let body_w = if body_longest > 0 {
        body_longest as f32 * 6.5 + fold_pad + 14.0
    } else {
        0.0
    };
    let width = stereo_w
        .max(header_w)
        .max(extra_w)
        .max(body_w)
        .clamp(160.0, 340.0);

    let mut h = 10.0;
    if !stereo.is_empty() {
        h += 15.0;
    }
    if header_line.is_some_and(|s| !s.is_empty()) {
        h += 16.0;
    }
    let shown_extra = extra_lines.iter().filter(|s| !s.is_empty()).count();
    if shown_extra > 0 {
        h += shown_extra as f32 * 16.0;
    }
    if let Some(b) = body {
        let chars_per_line = ((width - 22.0) / 6.3).max(18.0);
        let mut lines = 0usize;
        for line in b.lines() {
            lines += ((line.chars().count().max(1) as f32) / chars_per_line).ceil() as usize;
        }
        let lines = lines.clamp(1, 8);
        h += lines as f32 * 15.0 + 6.0;
    }
    (width, h.max(46.0))
}

pub fn fit_package_folder_size(label: &str, members: &[String], has_children: bool) -> (f32, f32) {
    let label_w = label.chars().count() as f32 * 8.2 + 36.0;
    let member_w = members
        .iter()
        .take(8)
        .map(|m| m.chars().count() as f32 * 7.2 + 28.0)
        .fold(0.0_f32, f32::max);
    let width = label_w.max(member_w).clamp(135.0, 340.0);
    let height = if has_children {
        90.0
    } else if !members.is_empty() {
        PACKAGE_TAB_H + 22.0 + (members.len().min(8) as f32) * 15.0 + 10.0
    } else {
        64.0
    };
    (width, height)
}

pub fn fit_actor_stick_figure_size(label: &str, type_name: Option<&str>) -> (f32, f32) {
    let title_len = label.chars().count() + type_name.map_or(0, |t| t.chars().count() + 3);
    let width = (title_len as f32 * 7.6 + 24.0).clamp(88.0, 240.0);
    (width, 74.0)
}
