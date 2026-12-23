use super::*;

pub(crate) fn push_part_def_features(
    def_id: &ElementId,
    graph: &DefinitionGraph,
    out: &mut Vec<CompletionItem>,
) {
    let Some(pd) = graph.resolve_part_def(def_id) else {
        return;
    };
    for port in &pd.ports {
        push_candidate(
            out,
            port.name.clone(),
            port.name.clone(),
            CompletionKind::Port,
            Some(format!(
                "port : {}",
                port.port_def
                    .as_ref()
                    .map(|p| p.short_name())
                    .unwrap_or("<untyped>")
            )),
            None,
            1,
        );
    }
    for part in &pd.parts {
        push_candidate(
            out,
            part.name.clone(),
            part.name.clone(),
            CompletionKind::Usage,
            Some(format!(
                "part : {}",
                part.type_def
                    .as_ref()
                    .map(|p| p.short_name())
                    .unwrap_or("<untyped>")
            )),
            None,
            1,
        );
    }
    for attr in &pd.attribute_usages {
        push_candidate(
            out,
            attr.name.clone(),
            attr.name.clone(),
            CompletionKind::Attribute,
            Some(format!(
                "attribute{}",
                attr.type_name
                    .as_deref()
                    .map(|t| format!(" : {t}"))
                    .unwrap_or_default()
            )),
            None,
            1,
        );
    }
    for attr in &pd.attributes {
        push_candidate(
            out,
            attr.clone(),
            attr.clone(),
            CompletionKind::Attribute,
            Some("attribute".to_string()),
            None,
            2,
        );
    }
}

pub(crate) fn push_feature_chain_members(
    chain: &[String],
    sources: &CandidateSources<'_>,
    out: &mut Vec<CompletionItem>,
) {
    let graph = sources.graph;
    let Some(head) = chain.first() else {
        return;
    };

    // Locate starting usage or definition matching `head`.
    let mut current_part_def: Option<ElementId> = None;
    let mut current_port_def: Option<ElementId> = None;
    let mut nested_parts: Vec<&syssur_model::PartUsage> = Vec::new();
    let mut inline_ports: Vec<&syssur_model::PortUsage> = Vec::new();
    let mut inline_attrs: Vec<&syssur_model::AttributeUsage> = Vec::new();

    if let Some(pd) = graph
        .part_defs
        .values()
        .find(|pd| pd.name == *head || pd.id.short_name() == head)
    {
        current_part_def = Some(pd.id.clone());
    } else if let Some(pu) = graph
        .top_level_parts
        .values()
        .find(|pu| pu.name == *head || pu.id.short_name() == head)
    {
        current_part_def = pu.type_def.clone();
        nested_parts.extend(&pu.nested_parts);
        inline_ports.extend(&pu.ports);
        inline_attrs.extend(&pu.attributes);
    } else {
        // Search nested parts & ports inside all PartDefs.
        'search: for pd in graph.part_defs.values() {
            for np in &pd.parts {
                if np.name == *head {
                    current_part_def = np.type_def.clone();
                    nested_parts.extend(&np.nested_parts);
                    inline_ports.extend(&np.ports);
                    inline_attrs.extend(&np.attributes);
                    break 'search;
                }
            }
            for port in &pd.ports {
                if port.name == *head {
                    current_port_def = port.port_def.clone();
                    break 'search;
                }
            }
        }
    }

    // Walk remaining `.` hops in chain.
    for step in chain.iter().skip(1) {
        let mut advanced = false;
        if let Some(ref pd_id) = current_part_def.clone() {
            if let Some(pd) = graph.resolve_part_def(pd_id) {
                if let Some(np) = pd.parts.iter().find(|p| p.name == *step) {
                    current_part_def = np.type_def.clone();
                    current_port_def = None;
                    nested_parts = np.nested_parts.iter().collect();
                    inline_ports = np.ports.iter().collect();
                    inline_attrs = np.attributes.iter().collect();
                    advanced = true;
                } else if let Some(port) = pd.ports.iter().find(|p| p.name == *step) {
                    current_part_def = None;
                    current_port_def = port.port_def.clone();
                    nested_parts.clear();
                    inline_ports.clear();
                    inline_attrs.clear();
                    advanced = true;
                }
            }
        }
        if !advanced {
            if let Some(np) = nested_parts.iter().find(|p| p.name == *step).copied() {
                current_part_def = np.type_def.clone();
                nested_parts = np.nested_parts.iter().collect();
                inline_ports = np.ports.iter().collect();
                inline_attrs = np.attributes.iter().collect();
            } else {
                current_part_def = None;
                current_port_def = None;
                nested_parts.clear();
                inline_ports.clear();
                inline_attrs.clear();
                break;
            }
        }
    }

    if let Some(ref pd_id) = current_part_def {
        push_part_def_features(pd_id, graph, out);
    }
    if let Some(ref port_id) = current_port_def {
        if let Some(port_def) = graph.port_defs.get(port_id).or_else(|| {
            graph
                .port_defs
                .values()
                .find(|p| p.name == port_id.short_name())
        }) {
            for feat in &port_def.features {
                push_candidate(
                    out,
                    feat.clone(),
                    feat.clone(),
                    CompletionKind::Attribute,
                    Some(format!("feature on {}", port_def.name)),
                    None,
                    1,
                );
            }
            for np in &port_def.nested_ports {
                push_candidate(
                    out,
                    np.name.clone(),
                    np.name.clone(),
                    CompletionKind::Port,
                    Some(format!("port on {}", port_def.name)),
                    None,
                    1,
                );
            }
        }
    }
    for np in nested_parts {
        push_candidate(
            out,
            np.name.clone(),
            np.name.clone(),
            CompletionKind::Usage,
            Some("part".to_string()),
            None,
            1,
        );
    }
    for port in inline_ports {
        push_candidate(
            out,
            port.name.clone(),
            port.name.clone(),
            CompletionKind::Port,
            Some("port".to_string()),
            None,
            1,
        );
    }
    for attr in inline_attrs {
        push_candidate(
            out,
            attr.name.clone(),
            attr.name.clone(),
            CompletionKind::Attribute,
            Some("attribute".to_string()),
            None,
            1,
        );
    }
}
