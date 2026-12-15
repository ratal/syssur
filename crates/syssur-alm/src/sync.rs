use crate::config::TrackerMapping;
#[cfg(not(target_arch = "wasm32"))]
use crate::connector::AlmConnector;
use crate::model::{
    compute_sync_hash, AlmError, AlmItemKind, AlmItemMeta, AlmProviderKind, AlmRecord,
    AlmTraceKind, AlmTraceRef,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_cmd::TextEdit;
use syssur_model::{
    DefinitionGraph, ElementId, MetadataAnnotation, RelationshipKind, Span, SysmlElementKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncDirection {
    Pull,
    Push,
    #[default]
    Bidirectional,
}

impl SyncDirection {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Pull => "Pull (ALM -> .sysml)",
            Self::Push => "Push (.sysml -> ALM)",
            Self::Bidirectional => "Bidirectional (3-way)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConflictResolution {
    #[default]
    Skip,
    KeepLocal,
    TakeRemote,
}

impl ConflictResolution {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Skip => "Skip",
            Self::KeepLocal => "Keep Local (.sysml -> ALM)",
            Self::TakeRemote => "Take Remote (ALM -> .sysml)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SyncActionKind {
    PullCreate,
    PullUpdate,
    PushCreate,
    PushUpdate,
    Conflict,
    Unchanged,
}

impl SyncActionKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::PullCreate => "Pull New",
            Self::PullUpdate => "Pull Update",
            Self::PushCreate => "Push New",
            Self::PushUpdate => "Push Update",
            Self::Conflict => "Conflict",
            Self::Unchanged => "Unchanged",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAlmElement {
    pub element_id: ElementId,
    pub span: Span,
    pub alm_meta: Option<AlmItemMeta>,
    pub alm_meta_span: Option<Span>,
    pub is_usage: bool,
    pub record: AlmRecord,
    pub local_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPlanItem {
    pub id_key: String,
    pub tracker_id: String,
    pub item_kind: AlmItemKind,
    pub action: SyncActionKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<LocalAlmElement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<AlmRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version: Option<String>,
    #[serde(default)]
    pub resolution: ConflictResolution,
    #[serde(default = "default_true")]
    pub selected: bool,
    pub summary: String,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncPlan {
    pub provider: AlmProviderKind,
    pub connection_name: String,
    pub tracker_id: String,
    pub direction: SyncDirection,
    pub items: Vec<SyncPlanItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedItemUpdate {
    pub element_id: Option<ElementId>,
    pub element_span: Option<Span>,
    pub alm_meta_span: Option<Span>,
    pub is_usage: bool,
    pub record: AlmRecord,
    pub overwrite_content: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SyncExecutionReport {
    pub pulled_created: usize,
    pub pulled_updated: usize,
    pub pushed_created: usize,
    pub pushed_updated: usize,
    pub skipped: usize,
    pub text_edits: Vec<TextEdit>,
    pub warnings: Vec<String>,
}

fn find_alm_annotation<'a>(
    graph: &'a DefinitionGraph,
    elem_id: &ElementId,
) -> Option<(&'a MetadataAnnotation, AlmItemMeta)> {
    graph.metadata_annotations.iter().find_map(|ann| {
        if &ann.target == elem_id {
            AlmItemMeta::from_annotation(ann).map(|meta| (ann, meta))
        } else {
            None
        }
    })
}

fn elem_in_mapping_scope(elem_id: &ElementId, mapping: &TrackerMapping) -> bool {
    let pkg = mapping.target_package.trim();
    if pkg.is_empty() {
        return true;
    }
    let s = elem_id.as_str();
    s == pkg || s.starts_with(&format!("{pkg}::"))
}

pub fn extract_local_alm_records(
    graph: &DefinitionGraph,
    mapping: &TrackerMapping,
) -> Vec<LocalAlmElement> {
    let mut out = Vec::new();
    match mapping.item_kind {
        AlmItemKind::Requirement => {
            for req in graph.requirements.values() {
                if !elem_in_mapping_scope(&req.id, mapping) {
                    continue;
                }
                let ann_meta = find_alm_annotation(graph, &req.id);
                let alm_meta = ann_meta.as_ref().map(|(_, m)| m.clone());
                let alm_meta_span = ann_meta.as_ref().map(|(a, _)| a.span.clone());

                let mut traces = Vec::new();
                if mapping.sync_traces {
                    for link in &graph.trace_links {
                        if link.requirement == req.id {
                            let tk = match link.kind {
                                RelationshipKind::Verify => AlmTraceKind::Verify,
                                RelationshipKind::Derivation => AlmTraceKind::Derive,
                                RelationshipKind::Refinement => AlmTraceKind::Refine,
                                _ => AlmTraceKind::Satisfy,
                            };
                            traces.push(AlmTraceRef {
                                kind: tk,
                                target_external_id: None,
                                target_name: link.target.clone(),
                            });
                        }
                    }
                }

                let mut rec = AlmRecord {
                    external_id: alm_meta
                        .as_ref()
                        .map(|m| m.id.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_default(),
                    tracker_id: mapping.tracker_id.clone(),
                    key: req.short_id.clone(),
                    kind: AlmItemKind::Requirement,
                    title: req.name.clone(),
                    description: req.doc.clone().unwrap_or_default(),
                    require_constraints: req.require_constraints.clone(),
                    assume_constraints: req.assume_constraints.clone(),
                    constraint_expr: None,
                    status: alm_meta
                        .as_ref()
                        .map(|m| m.status.clone())
                        .filter(|s| !s.is_empty()),
                    priority: None,
                    parent_external_id: None,
                    version: alm_meta
                        .as_ref()
                        .map(|m| m.version.clone())
                        .filter(|s| !s.is_empty()),
                    modified_at: None,
                    url: alm_meta
                        .as_ref()
                        .map(|m| m.url.clone())
                        .filter(|s| !s.is_empty()),
                    traces,
                    extra_fields: BTreeMap::new(),
                };
                let local_hash = compute_sync_hash(&rec);
                rec.extra_fields
                    .insert("sysml_qn".into(), req.id.as_str().into());
                out.push(LocalAlmElement {
                    element_id: req.id.clone(),
                    span: req.span.clone(),
                    alm_meta,
                    alm_meta_span,
                    is_usage: req.is_usage,
                    record: rec,
                    local_hash,
                });
            }
        }
        AlmItemKind::Constraint => {
            for elem in graph.generic_elements.values() {
                if !matches!(
                    elem.kind,
                    SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint
                ) {
                    continue;
                }
                if !elem_in_mapping_scope(&elem.id, mapping) {
                    continue;
                }
                let ann_meta = find_alm_annotation(graph, &elem.id);
                let alm_meta = ann_meta.as_ref().map(|(_, m)| m.clone());
                let alm_meta_span = ann_meta.as_ref().map(|(a, _)| a.span.clone());

                let mut rec = AlmRecord {
                    external_id: alm_meta
                        .as_ref()
                        .map(|m| m.id.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_default(),
                    tracker_id: mapping.tracker_id.clone(),
                    key: elem.short_id.clone(),
                    kind: AlmItemKind::Constraint,
                    title: elem.name.clone(),
                    description: elem.doc.clone().unwrap_or_default(),
                    require_constraints: Vec::new(),
                    assume_constraints: Vec::new(),
                    constraint_expr: elem.result_expr.clone(),
                    status: alm_meta
                        .as_ref()
                        .map(|m| m.status.clone())
                        .filter(|s| !s.is_empty()),
                    priority: None,
                    parent_external_id: None,
                    version: alm_meta
                        .as_ref()
                        .map(|m| m.version.clone())
                        .filter(|s| !s.is_empty()),
                    modified_at: None,
                    url: alm_meta
                        .as_ref()
                        .map(|m| m.url.clone())
                        .filter(|s| !s.is_empty()),
                    traces: Vec::new(),
                    extra_fields: BTreeMap::new(),
                };
                let local_hash = compute_sync_hash(&rec);
                rec.extra_fields
                    .insert("sysml_qn".into(), elem.id.as_str().into());
                out.push(LocalAlmElement {
                    element_id: elem.id.clone(),
                    span: elem.span.clone(),
                    alm_meta,
                    alm_meta_span,
                    is_usage: !elem.is_def,
                    record: rec,
                    local_hash,
                });
            }
        }
    }
    out
}

pub fn compute_sync_plan(
    local: &[LocalAlmElement],
    remote: &[AlmRecord],
    direction: SyncDirection,
    mapping: &TrackerMapping,
    provider: AlmProviderKind,
    connection_name: &str,
) -> SyncPlan {
    let mut matched_remote: BTreeSet<usize> = BTreeSet::new();
    let mut items = Vec::new();

    for loc in local {
        let remote_idx = find_matching_remote(loc, remote, &matched_remote);
        if let Some(r_idx) = remote_idx {
            matched_remote.insert(r_idx);
            let rem = &remote[r_idx];
            let rem_hash = compute_sync_hash(rem);
            let base_hash = loc
                .alm_meta
                .as_ref()
                .map(|m| m.sync_hash.trim())
                .filter(|s| !s.is_empty());
            let base_ver = loc
                .alm_meta
                .as_ref()
                .map(|m| m.version.trim())
                .filter(|s| !s.is_empty());

            let local_changed = match base_hash {
                Some(bh) => bh != loc.local_hash,
                None => true,
            };
            let remote_changed = match (base_hash, base_ver, rem.version.as_deref()) {
                (Some(bh), Some(bv), Some(rv)) => bv != rv || bh != rem_hash,
                (Some(bh), _, _) => bh != rem_hash,
                (None, _, _) => true,
            };

            let (action, selected, summary) = if loc.local_hash == rem_hash
                && loc.alm_meta.as_ref().is_some_and(|m| !m.id.is_empty())
            {
                (
                    SyncActionKind::Unchanged,
                    false,
                    format!(
                        "'{}' is up to date (id {})",
                        loc.record.title, rem.external_id
                    ),
                )
            } else if local_changed && remote_changed {
                match direction {
                    SyncDirection::Pull => (
                        SyncActionKind::PullUpdate,
                        true,
                        format!("Pull update '{}' (remote {})", rem.title, rem.external_id),
                    ),
                    SyncDirection::Push => (
                        SyncActionKind::PushUpdate,
                        true,
                        format!(
                            "Push update '{}' (remote {})",
                            loc.record.title, rem.external_id
                        ),
                    ),
                    SyncDirection::Bidirectional => (
                        SyncActionKind::Conflict,
                        true,
                        format!(
                            "Both local '{}' and remote {} changed",
                            loc.record.title, rem.external_id
                        ),
                    ),
                }
            } else if remote_changed {
                let act = if direction == SyncDirection::Push {
                    SyncActionKind::Unchanged
                } else {
                    SyncActionKind::PullUpdate
                };
                (
                    act,
                    act != SyncActionKind::Unchanged,
                    format!("Remote {} updated '{}'", rem.external_id, rem.title),
                )
            } else if local_changed {
                let act = if direction == SyncDirection::Pull {
                    SyncActionKind::Unchanged
                } else {
                    SyncActionKind::PushUpdate
                };
                (
                    act,
                    act != SyncActionKind::Unchanged,
                    format!("Local '{}' modified", loc.record.title),
                )
            } else {
                (
                    SyncActionKind::Unchanged,
                    false,
                    format!("'{}' is unchanged", loc.record.title),
                )
            };

            items.push(SyncPlanItem {
                id_key: format!("ext:{}", rem.external_id),
                tracker_id: mapping.tracker_id.clone(),
                item_kind: mapping.item_kind,
                action,
                local: Some(loc.clone()),
                remote: Some(rem.clone()),
                base_version: base_ver.map(str::to_string),
                resolution: ConflictResolution::default(),
                selected,
                summary,
            });
        } else if direction != SyncDirection::Pull {
            items.push(SyncPlanItem {
                id_key: format!("local:{}", loc.element_id),
                tracker_id: mapping.tracker_id.clone(),
                item_kind: mapping.item_kind,
                action: SyncActionKind::PushCreate,
                local: Some(loc.clone()),
                remote: None,
                base_version: None,
                resolution: ConflictResolution::default(),
                selected: true,
                summary: format!("New local '{}' -> create in ALM", loc.record.title),
            });
        }
    }

    if direction != SyncDirection::Push {
        for (idx, rem) in remote.iter().enumerate() {
            if matched_remote.contains(&idx) {
                continue;
            }
            items.push(SyncPlanItem {
                id_key: format!("ext:{}", rem.external_id),
                tracker_id: mapping.tracker_id.clone(),
                item_kind: mapping.item_kind,
                action: SyncActionKind::PullCreate,
                local: None,
                remote: Some(rem.clone()),
                base_version: rem.version.clone(),
                resolution: ConflictResolution::default(),
                selected: true,
                summary: format!(
                    "New remote {} '{}' -> pull into .sysml",
                    rem.external_id, rem.title
                ),
            });
        }
    }

    SyncPlan {
        provider,
        connection_name: connection_name.to_string(),
        tracker_id: mapping.tracker_id.clone(),
        direction,
        items,
    }
}

fn find_matching_remote(
    loc: &LocalAlmElement,
    remote: &[AlmRecord],
    used: &BTreeSet<usize>,
) -> Option<usize> {
    if let Some(ref meta) = loc.alm_meta {
        if !meta.id.trim().is_empty() {
            if let Some((i, _)) = remote
                .iter()
                .enumerate()
                .find(|(i, r)| !used.contains(i) && r.external_id == meta.id)
            {
                return Some(i);
            }
        }
    }
    if let Some(ref key) = loc.record.key {
        if let Some((i, _)) = remote.iter().enumerate().find(|(i, r)| {
            !used.contains(i) && (r.key.as_deref() == Some(key.as_str()) || &r.external_id == key)
        }) {
            return Some(i);
        }
    }
    let norm_loc = sanitize_sysml_ident(&loc.record.title).to_ascii_lowercase();
    remote.iter().enumerate().find_map(|(i, r)| {
        if used.contains(&i) {
            return None;
        }
        let norm_rem = sanitize_sysml_ident(&r.title).to_ascii_lowercase();
        (norm_rem == norm_loc).then_some(i)
    })
}

pub fn sanitize_sysml_ident(raw: &str) -> String {
    let mut parts = Vec::new();
    let mut cur = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            parts.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    let mut out = String::new();
    for p in parts {
        let mut chars = p.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        return "AlmItem".to_string();
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert_str(0, "Item_");
    }
    out
}

fn build_alm_meta_for(
    provider: AlmProviderKind,
    mapping: &TrackerMapping,
    rec: &AlmRecord,
) -> AlmItemMeta {
    AlmItemMeta {
        provider: provider.as_str().to_string(),
        tracker: if !rec.tracker_id.trim().is_empty() {
            rec.tracker_id.clone()
        } else {
            mapping.tracker_id.clone()
        },
        id: rec.external_id.clone(),
        version: rec.version.clone().unwrap_or_else(|| "1".to_string()),
        url: rec.url.clone().unwrap_or_default(),
        status: rec.status.clone().unwrap_or_default(),
        sync_hash: compute_sync_hash(rec),
    }
}

fn format_new_sysml_element(
    rec: &AlmRecord,
    mapping: &TrackerMapping,
    meta: &AlmItemMeta,
    indent: &str,
) -> String {
    let ident = sanitize_sysml_ident(&rec.title);
    let inner = format!("{indent}    ");
    let kw = match rec.kind {
        AlmItemKind::Requirement => {
            if mapping.is_usage {
                "requirement"
            } else {
                "requirement def"
            }
        }
        AlmItemKind::Constraint => {
            if mapping.is_usage {
                "constraint"
            } else {
                "constraint def"
            }
        }
    };
    let short_part = rec
        .key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|k| format!(" <'{}'>", k.replace('\'', "")))
        .unwrap_or_default();

    let mut lines = Vec::new();
    lines.push(format!("{indent}{kw}{short_part} {ident} {{"));
    if !rec.description.trim().is_empty() {
        let safe_doc = rec.description.replace("/*", "/ *").replace("*/", "* /");
        lines.push(format!("{inner}doc /* {safe_doc} */"));
    }
    for ac in &rec.assume_constraints {
        let trimmed = ac.trim().trim_end_matches(';');
        if !trimmed.is_empty() {
            lines.push(format!("{inner}assume constraint {{ {trimmed} }}"));
        }
    }
    for rc in &rec.require_constraints {
        let trimmed = rc.trim().trim_end_matches(';');
        if !trimmed.is_empty() {
            lines.push(format!("{inner}require constraint {{ {trimmed} }}"));
        }
    }
    if rec.kind == AlmItemKind::Constraint {
        if let Some(ref expr) = rec.constraint_expr {
            let trimmed = expr.trim().trim_end_matches(';');
            if !trimmed.is_empty() {
                lines.push(format!("{inner}{trimmed}"));
            }
        }
    }
    lines.push(meta.to_sysml_block(&inner));
    lines.push(format!("{indent}}}"));
    lines.join("\n")
}

fn detect_indent_before(src: &str, offset: usize) -> String {
    let before = &src[..offset.min(src.len())];
    let line_start = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
    before[line_start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

fn rewrite_existing_element_text(
    elem_src: &str,
    rec: &AlmRecord,
    mapping: &TrackerMapping,
    meta: &AlmItemMeta,
    base_indent: &str,
    alm_meta_rel_span: Option<(usize, usize)>,
    overwrite_content: bool,
) -> String {
    let inner_indent = format!("{base_indent}    ");
    let meta_block = meta.to_sysml_block(&inner_indent);

    if !overwrite_content {
        // Metadata-only update after a Push: replace @AlmItem block or insert before closing '}'
        if let Some((rs, re)) = alm_meta_rel_span {
            if rs <= re && re <= elem_src.len() {
                let line_start = elem_src[..rs].rfind('\n').map(|p| p + 1).unwrap_or(rs);
                let replace_start = if elem_src[line_start..rs].chars().all(|c| c.is_whitespace()) {
                    line_start
                } else {
                    rs
                };
                let mut out = String::with_capacity(elem_src.len() + meta_block.len());
                out.push_str(&elem_src[..replace_start]);
                out.push_str(&meta_block);
                out.push_str(&elem_src[re..]);
                return out;
            }
        }
        if let Some(semi) = elem_src.rfind(';') {
            if !elem_src.contains('{') {
                return format!(
                    "{} {{\n{meta_block}\n{base_indent}}}",
                    elem_src[..semi].trim_end()
                );
            }
        }
        if let Some(close) = elem_src.rfind('}') {
            let mut out = String::with_capacity(elem_src.len() + meta_block.len() + 2);
            out.push_str(elem_src[..close].trim_end());
            out.push('\n');
            out.push_str(&meta_block);
            out.push('\n');
            out.push_str(base_indent);
            out.push('}');
            return out;
        }
        return elem_src.to_string();
    }

    // PullUpdate / TakeRemote: preserve any extra local statements (attributes, subject, etc.)
    // by keeping non-managed lines while refreshing doc, constraints, and @AlmItem.
    let Some(open_brace) = elem_src.find('{') else {
        return format_new_sysml_element(rec, mapping, meta, base_indent);
    };
    let Some(close_brace) = elem_src.rfind('}') else {
        return format_new_sysml_element(rec, mapping, meta, base_indent);
    };

    let header = elem_src[..open_brace].trim_end();
    let body_raw = match alm_meta_rel_span {
        Some((rs, re)) if rs > open_brace && re <= close_brace => {
            let mut s = String::new();
            s.push_str(&elem_src[open_brace + 1..rs]);
            s.push_str(&elem_src[re..close_brace]);
            s
        }
        _ => elem_src[open_brace + 1..close_brace].to_string(),
    };

    let preserved = strip_managed_body_clauses(&body_raw);
    let mut lines = Vec::new();
    lines.push(format!("{header} {{"));
    if !rec.description.trim().is_empty() {
        let safe_doc = rec.description.replace("/*", "/ *").replace("*/", "* /");
        lines.push(format!("{inner_indent}doc /* {safe_doc} */"));
    }
    for line in preserved {
        lines.push(line);
    }
    for ac in &rec.assume_constraints {
        let trimmed = ac.trim().trim_end_matches(';');
        if !trimmed.is_empty() {
            lines.push(format!("{inner_indent}assume constraint {{ {trimmed} }}"));
        }
    }
    for rc in &rec.require_constraints {
        let trimmed = rc.trim().trim_end_matches(';');
        if !trimmed.is_empty() {
            lines.push(format!("{inner_indent}require constraint {{ {trimmed} }}"));
        }
    }
    if rec.kind == AlmItemKind::Constraint {
        if let Some(ref expr) = rec.constraint_expr {
            let trimmed = expr.trim().trim_end_matches(';');
            if !trimmed.is_empty() {
                lines.push(format!("{inner_indent}{trimmed}"));
            }
        }
    }
    lines.push(meta_block);
    lines.push(format!("{base_indent}}}"));
    lines.join("\n")
}

fn strip_managed_body_clauses(body: &str) -> Vec<String> {
    let mut kept = Vec::new();
    let mut in_doc = false;
    for raw_line in body.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if in_doc {
            if trimmed.contains("*/") {
                in_doc = false;
            }
            continue;
        }
        if trimmed.starts_with("doc /*") {
            if !trimmed.contains("*/") {
                in_doc = true;
            }
            continue;
        }
        if trimmed.starts_with("require constraint")
            || trimmed.starts_with("assume constraint")
            || trimmed.starts_with("@AlmItem")
        {
            continue;
        }
        kept.push(raw_line.to_string());
    }
    kept
}

/// Plans non-overlapping `TextEdit`s across workspace `.sysml` files for pulled/pushed items.
pub fn plan_sysml_edits(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    mapping: &TrackerMapping,
    provider: AlmProviderKind,
    updates: &[AppliedItemUpdate],
) -> Result<Vec<TextEdit>, AlmError> {
    let mut edits: Vec<TextEdit> = Vec::new();
    let mut new_blocks: Vec<String> = Vec::new();

    for upd in updates {
        let meta = build_alm_meta_for(provider, mapping, &upd.record);
        if let Some(ref span) = upd.element_span {
            let Some(src) = files.get(&span.file) else {
                continue;
            };
            if span.start <= span.end && span.end <= src.len() {
                let elem_src = &src[span.start..span.end];
                let base_indent = detect_indent_before(src, span.start);
                let rel_meta = upd.alm_meta_span.as_ref().and_then(|ms| {
                    (ms.file == span.file && ms.start >= span.start && ms.end <= span.end)
                        .then_some((ms.start - span.start, ms.end - span.start))
                });
                let replacement = rewrite_existing_element_text(
                    elem_src,
                    &upd.record,
                    mapping,
                    &meta,
                    &base_indent,
                    rel_meta,
                    upd.overwrite_content,
                );
                edits.push(TextEdit {
                    file: span.file.clone(),
                    start: span.start,
                    end: span.end,
                    replacement,
                });
            }
        } else {
            new_blocks.push(format_new_sysml_element(
                &upd.record,
                mapping,
                &meta,
                "    ",
            ));
        }
    }

    if !new_blocks.is_empty() {
        let target_file = mapping.target_file.trim();
        let pkg_name = if mapping.target_package.trim().is_empty() {
            "Requirements"
        } else {
            mapping.target_package.trim()
        };
        let combined = new_blocks.join("\n");
        let pkg_id = ElementId::new(pkg_name);

        if let Some(pkg) = graph.packages.get(&pkg_id) {
            if let Some(src) = files.get(&pkg.span.file) {
                if pkg.span.end > 0 && pkg.span.end <= src.len() {
                    if let Some(close_rel) = src[pkg.span.start..pkg.span.end].rfind('}') {
                        let insert_at = pkg.span.start + close_rel;
                        let needs_nl = insert_at > 0 && src.as_bytes()[insert_at - 1] != b'\n';
                        let prefix = if needs_nl { "\n" } else { "" };
                        edits.push(TextEdit {
                            file: pkg.span.file.clone(),
                            start: insert_at,
                            end: insert_at,
                            replacement: format!("{prefix}{combined}\n"),
                        });
                    }
                }
            }
        } else if let Some(existing) = files.get(target_file) {
            let pos = existing.len();
            let needs_nl = !existing.is_empty() && !existing.ends_with('\n');
            let sep = if needs_nl {
                "\n\n"
            } else if !existing.is_empty() {
                "\n"
            } else {
                ""
            };
            edits.push(TextEdit {
                file: target_file.to_string(),
                start: pos,
                end: pos,
                replacement: format!("{sep}package {pkg_name} {{\n{combined}\n}}\n"),
            });
        } else {
            edits.push(TextEdit {
                file: target_file.to_string(),
                start: 0,
                end: 0,
                replacement: format!("package {pkg_name} {{\n{combined}\n}}\n"),
            });
        }
    }

    // Sort descending by (file, start, end) so reverse application preserves all offsets.
    edits.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| b.start.cmp(&a.start))
            .then_with(|| b.end.cmp(&a.end))
    });
    Ok(edits)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn execute_sync(
    connector: &dyn AlmConnector,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    mapping: &TrackerMapping,
    plan: &SyncPlan,
) -> Result<SyncExecutionReport, AlmError> {
    let mut report = SyncExecutionReport::default();
    let mut local_updates = Vec::new();

    for item in &plan.items {
        if !item.selected || item.action == SyncActionKind::Unchanged {
            continue;
        }
        let effective = match item.action {
            SyncActionKind::Conflict => match item.resolution {
                ConflictResolution::Skip => {
                    report.skipped += 1;
                    continue;
                }
                ConflictResolution::KeepLocal => SyncActionKind::PushUpdate,
                ConflictResolution::TakeRemote => SyncActionKind::PullUpdate,
            },
            other => other,
        };

        match effective {
            SyncActionKind::PullCreate => {
                if let Some(ref rem) = item.remote {
                    report.pulled_created += 1;
                    local_updates.push(AppliedItemUpdate {
                        element_id: None,
                        element_span: None,
                        alm_meta_span: None,
                        is_usage: mapping.is_usage,
                        record: rem.clone(),
                        overwrite_content: true,
                    });
                }
            }
            SyncActionKind::PullUpdate => {
                if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                    report.pulled_updated += 1;
                    local_updates.push(AppliedItemUpdate {
                        element_id: Some(loc.element_id.clone()),
                        element_span: Some(loc.span.clone()),
                        alm_meta_span: loc.alm_meta_span.clone(),
                        is_usage: loc.is_usage,
                        record: rem.clone(),
                        overwrite_content: true,
                    });
                }
            }
            SyncActionKind::PushCreate => {
                if let Some(loc) = &item.local {
                    let created = connector.create_item(mapping, &loc.record)?;
                    report.pushed_created += 1;
                    local_updates.push(AppliedItemUpdate {
                        element_id: Some(loc.element_id.clone()),
                        element_span: Some(loc.span.clone()),
                        alm_meta_span: loc.alm_meta_span.clone(),
                        is_usage: loc.is_usage,
                        record: created,
                        overwrite_content: false,
                    });
                }
            }
            SyncActionKind::PushUpdate => {
                if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                    let mut to_push = loc.record.clone();
                    to_push.external_id = rem.external_id.clone();
                    to_push.url = rem.url.clone().or(to_push.url);
                    let updated = connector.update_item(mapping, &to_push)?;
                    report.pushed_updated += 1;
                    local_updates.push(AppliedItemUpdate {
                        element_id: Some(loc.element_id.clone()),
                        element_span: Some(loc.span.clone()),
                        alm_meta_span: loc.alm_meta_span.clone(),
                        is_usage: loc.is_usage,
                        record: updated,
                        overwrite_content: false,
                    });
                }
            }
            SyncActionKind::Conflict | SyncActionKind::Unchanged => {}
        }
    }

    if !local_updates.is_empty() {
        report.text_edits = plan_sysml_edits(
            files,
            graph,
            mapping,
            connector.provider_kind(),
            &local_updates,
        )?;
    }

    Ok(report)
}
