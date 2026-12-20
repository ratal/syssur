//! Standard `Views::asTextualNotation` renderer (SysML v2 §7.26 / §9.2.20).
//! Emits canonical SysML v2 textual notation for the elements exposed & filtered
//! by a `ViewScope`, either when a view specifies `render asTextualNotation;`
//! or when the user toggles Textual mode on any view tab.

use super::{
    annotations_for_element, filter_allows_element, generic_element_metaclass,
    view_filter_for_scope, ViewScope,
};
use egui::{Color32, FontId, RichText, ScrollArea, Ui};
use syssur_model::{DefinitionGraph, ElementId, PartUsage, SysmlElementKind, ViewFilter};

fn scope_matches_element(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    id: &ElementId,
    metaclass: &str,
) -> bool {
    match scope {
        ViewScope::SysmlView(_) | ViewScope::Workspace => filter.is_none_or(|f| {
            f.matches_element(id) && filter_allows_element(graph, f, id, metaclass)
        }),
        ViewScope::AdHocRoot(root_id) => {
            if id == root_id || id.as_str().starts_with(&format!("{}::", root_id.as_str())) {
                return true;
            }
            if let Some(pkg) = graph.packages.get(root_id) {
                if pkg.filtered_members.contains(id) {
                    return true;
                }
            }
            if let Some(pd) = graph.resolve_part_def(root_id) {
                if id == &pd.id || id.as_str().starts_with(&format!("{}::", pd.id.as_str())) {
                    return true;
                }
            }
            false
        }
    }
}

fn format_annotations_block(graph: &DefinitionGraph, id: &ElementId, indent: &str) -> String {
    let mut lines = Vec::new();
    for ann in annotations_for_element(graph, id) {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if ann.properties.is_empty() {
            lines.push(format!("{indent}@{short};"));
        } else {
            let props: Vec<String> = ann
                .properties
                .iter()
                .map(|(k, v)| format!("{k} = {v};"))
                .collect();
            lines.push(format!("{indent}@{short} {{ {} }}", props.join(" ")));
        }
    }
    lines.join("\n")
}

fn collect_matching_parts(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    part: &PartUsage,
    out: &mut Vec<PartUsage>,
) {
    if scope_matches_element(graph, scope, filter, &part.id, "PartUsage") {
        out.push(part.clone());
    }
    for nested in &part.nested_parts {
        collect_matching_parts(graph, scope, filter, nested, out);
    }
}

pub(crate) fn render_textual_view(graph: &DefinitionGraph, scope: &ViewScope) -> String {
    let filter = view_filter_for_scope(graph, scope);
    let mut lines = Vec::new();

    if let ViewScope::SysmlView(vid) = scope {
        if let Some(v) = graph.views.get(vid) {
            let mut hdr = format!("// View {} ({:?})", v.id, v.kind);
            if let Some(r) = &v.rendering {
                hdr.push_str(&format!(" — render {r}"));
            }
            lines.push(hdr);
        }
    }

    for pd in graph.part_defs.values() {
        if !scope_matches_element(graph, scope, filter.as_ref(), &pd.id, "PartDefinition") {
            continue;
        }
        let spec = if pd.specializes.is_empty() {
            String::new()
        } else {
            let s: Vec<_> = pd.specializes.iter().map(|t| t.short_name()).collect();
            format!(" :> {}", s.join(", "))
        };
        let anns = format_annotations_block(graph, &pd.id, "    ");
        if pd.attributes.is_empty()
            && pd.ports.is_empty()
            && pd.owned_features.is_empty()
            && anns.is_empty()
        {
            lines.push(format!("part def {}{spec};", pd.id));
        } else {
            lines.push(format!("part def {}{spec} {{", pd.id));
            if !anns.is_empty() {
                lines.push(anns);
            }
            for port in &pd.ports {
                let ty = port
                    .port_def
                    .as_ref()
                    .map(|t| {
                        format!(
                            " : {}{}",
                            if port.is_conjugated { "~" } else { "" },
                            t.short_name()
                        )
                    })
                    .unwrap_or_default();
                lines.push(format!("    port {}{ty};", port.name));
            }
            for attr in &pd.attribute_usages {
                lines.push(format!("    attribute {};", attr.display_label()));
            }
            for feat in &pd.owned_features {
                lines.push(format!("    {feat};"));
            }
            lines.push("}".to_string());
        }
    }

    for pdef in graph.port_defs.values() {
        if !scope_matches_element(graph, scope, filter.as_ref(), &pdef.id, "PortDefinition") {
            continue;
        }
        if pdef.features.is_empty() {
            lines.push(format!("port def {};", pdef.id));
        } else {
            lines.push(format!("port def {} {{", pdef.id));
            for feat in &pdef.features {
                lines.push(format!("    {feat};"));
            }
            lines.push("}".to_string());
        }
    }

    let mut matched_parts = Vec::new();
    for pu in graph.top_level_parts.values() {
        collect_matching_parts(graph, scope, filter.as_ref(), pu, &mut matched_parts);
    }
    for pd in graph.part_defs.values() {
        for pu in &pd.parts {
            collect_matching_parts(graph, scope, filter.as_ref(), pu, &mut matched_parts);
        }
    }
    for pu in matched_parts {
        let ty = pu
            .type_def
            .as_ref()
            .map(|t| format!(" : {}", t.short_name()))
            .unwrap_or_default();
        let mult = pu
            .multiplicity
            .map(|m| format!("[{m}]"))
            .unwrap_or_default();
        let anns = format_annotations_block(graph, &pu.id, "    ");
        if anns.is_empty() && pu.attributes.is_empty() && pu.owned_features.is_empty() {
            lines.push(format!("part {}{mult}{ty};", pu.id));
        } else {
            lines.push(format!("part {}{mult}{ty} {{", pu.id));
            if !anns.is_empty() {
                lines.push(anns);
            }
            for attr in &pu.attributes {
                lines.push(format!("    attribute {};", attr.display_label()));
            }
            for feat in &pu.owned_features {
                lines.push(format!("    {feat};"));
            }
            lines.push("}".to_string());
        }
    }

    for req in graph.requirements.values() {
        let mc = if req.is_usage {
            "RequirementUsage"
        } else {
            "RequirementDefinition"
        };
        if !scope_matches_element(graph, scope, filter.as_ref(), &req.id, mc) {
            continue;
        }
        let kw = if req.is_usage {
            "requirement"
        } else {
            "requirement def"
        };
        let ty = req
            .type_def
            .as_ref()
            .map(|t| format!(" : {}", t.short_name()))
            .unwrap_or_default();
        if req.assume_constraints.is_empty()
            && req.require_constraints.is_empty()
            && req.actors.is_empty()
            && req.stakeholders.is_empty()
            && req.framed_concerns.is_empty()
        {
            lines.push(format!("{kw} {}{ty};", req.id));
        } else {
            lines.push(format!("{kw} {}{ty} {{", req.id));
            for a in &req.actors {
                lines.push(format!("    actor {a};"));
            }
            for s in &req.stakeholders {
                lines.push(format!("    stakeholder {s};"));
            }
            for c in &req.assume_constraints {
                lines.push(format!("    {c};"));
            }
            for c in &req.require_constraints {
                lines.push(format!("    {c};"));
            }
            for f in &req.framed_concerns {
                lines.push(format!("    frame {};", f.short_name()));
            }
            lines.push("}".to_string());
        }
    }

    for act in graph.actions.values() {
        let mc = if act.is_def {
            "ActionDefinition"
        } else {
            "ActionUsage"
        };
        if !scope_matches_element(graph, scope, filter.as_ref(), &act.id, mc) {
            continue;
        }
        let kw = if act.is_def { "action def" } else { "action" };
        if act.children.is_empty() && act.return_param.is_none() {
            lines.push(format!("{kw} {};", act.id));
        } else {
            lines.push(format!("{kw} {} {{", act.id));
            for c in &act.children {
                if let Some(ref d) = c.detail {
                    lines.push(format!("    {d};"));
                } else {
                    lines.push(format!("    action {};", c.name));
                }
            }
            if let Some(ref ret) = act.return_param {
                lines.push(format!("    return {ret};"));
            }
            lines.push("}".to_string());
        }
    }

    for st in graph.states.values() {
        let mc = if st.is_def {
            "StateDefinition"
        } else {
            "StateUsage"
        };
        if !scope_matches_element(graph, scope, filter.as_ref(), &st.id, mc) {
            continue;
        }
        let kw = if st.is_def { "state def" } else { "state" };
        let par = if st.is_parallel { " parallel" } else { "" };
        if st.entry_action.is_none() && st.do_action.is_none() && st.exit_action.is_none() {
            lines.push(format!("{kw} {}{par};", st.id));
        } else {
            lines.push(format!("{kw} {}{par} {{", st.id));
            if let Some(ref e) = st.entry_action {
                lines.push(format!("    entry {e};"));
            }
            if let Some(ref d) = st.do_action {
                lines.push(format!("    do {d};"));
            }
            if let Some(ref x) = st.exit_action {
                lines.push(format!("    exit {x};"));
            }
            lines.push("}".to_string());
        }
    }

    for elem in graph.generic_elements.values() {
        if matches!(elem.kind, SysmlElementKind::Filter) {
            continue;
        }
        let mc = generic_element_metaclass(elem);
        if !scope_matches_element(graph, scope, filter.as_ref(), &elem.id, mc) {
            continue;
        }
        let keywords: Vec<&str> = if !elem.custom_keywords.is_empty() {
            elem.custom_keywords.iter().map(String::as_str).collect()
        } else if let Some(ref custom) = elem.custom_keyword {
            vec![custom.as_str()]
        } else {
            Vec::new()
        };
        let kw = if !keywords.is_empty() {
            let kws = keywords
                .iter()
                .map(|k| format!("#{k}"))
                .collect::<Vec<_>>()
                .join(" ");
            if elem.kind == syssur_model::SysmlElementKind::Metadata && elem.is_def {
                format!("{kws} metadata def")
            } else if elem.is_def {
                format!("{kws} def")
            } else {
                kws
            }
        } else if elem.is_def {
            format!("{:?} def", elem.kind).to_ascii_lowercase()
        } else {
            format!("{:?}", elem.kind).to_ascii_lowercase()
        };
        let ty = elem
            .type_ref
            .as_ref()
            .map(|t| format!(" : {}", t.short_name()))
            .unwrap_or_default();
        let spec = if elem.specializes.is_empty() {
            String::new()
        } else {
            let s: Vec<_> = elem.specializes.iter().map(|t| t.short_name()).collect();
            format!(" :> {}", s.join(", "))
        };
        let about = if elem.kind == syssur_model::SysmlElementKind::Metadata
            && !elem.annotated_elements.is_empty()
        {
            let ts: Vec<_> = elem
                .annotated_elements
                .iter()
                .map(|t| t.short_name())
                .collect();
            format!(" about {}", ts.join(", "))
        } else {
            String::new()
        };
        let header = if elem.is_anonymous && elem.kind == syssur_model::SysmlElementKind::Metadata {
            let type_name = elem
                .type_ref
                .as_ref()
                .map(|t| t.short_name())
                .unwrap_or("Metadata");
            format!("@{type_name}{about}")
        } else {
            format!("{kw} {}{ty}{spec}{about}", elem.id)
        };
        if elem.members.is_empty() && elem.result_expr.is_none() {
            lines.push(format!("{header};"));
        } else {
            lines.push(format!("{header} {{"));
            for m in &elem.members {
                lines.push(format!("    {m};"));
            }
            if let Some(ref res) = elem.result_expr {
                lines.push(format!("    {res}"));
            }
            lines.push("}".to_string());
        }
    }

    if lines.is_empty() {
        "// No matching SysML elements in view scope.".to_string()
    } else {
        lines.join("\n")
    }
}

pub(crate) fn render_textual_panel(ui: &mut Ui, graph: &DefinitionGraph, scope: &ViewScope) {
    let content = render_textual_view(graph, scope);
    ScrollArea::both().show(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(content)
                    .font(FontId::monospace(12.5))
                    .color(Color32::from_gray(225)),
            )
            .selectable(true),
        );
    });
}
