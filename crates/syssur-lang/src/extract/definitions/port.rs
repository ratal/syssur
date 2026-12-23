use super::*;

pub(super) fn extract_port(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    let mut direction = PortDirection::InOut;
    let mut item_type = None;
    let mut has_dir = false;
    let mut features = Vec::new();
    let mut nested_ports = Vec::new();
    if let Some(body) = &def.body {
        for member in body {
            let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
            if let MemberKind::Usage(usage) = &member.kind {
                if usage.kind == UsageKind::Port {
                    if let Some(np) = build_port_usage(&def_id, usage, mspan.clone(), graph) {
                        extract_prefix_metadata(&usage.prefix.metadata, &np.id, &mspan, graph);
                        let conj = if np.is_conjugated { "~" } else { "" };
                        let ty = np
                            .port_def
                            .as_ref()
                            .map(|t| format!(" : {conj}{}", t.short_name()))
                            .unwrap_or_default();
                        features.push(format!("port {}{ty}", np.name));
                        nested_ports.push(np);
                        continue;
                    }
                }
                let dir_prefix = usage
                    .prefix
                    .direction
                    .map(|d| match map_direction(d) {
                        PortDirection::In => "in ",
                        PortDirection::Out => "out ",
                        PortDirection::InOut => "inout ",
                    })
                    .unwrap_or("");
                if let Some(dir) = usage.prefix.direction {
                    let mapped = map_direction(dir);
                    if !has_dir {
                        direction = mapped;
                        has_dir = true;
                    } else if direction != mapped {
                        direction = PortDirection::InOut;
                    }
                }
                let ty_ref = first_type_ref(usage);
                if item_type.is_none() {
                    item_type = ty_ref.as_ref().map(|(id, _)| id.0.clone());
                }
                let kw = match usage.kind {
                    UsageKind::Attribute => "attribute ",
                    UsageKind::Ref => "ref ",
                    UsageKind::Item => "item ",
                    _ => "",
                };
                let name = usage_name(usage).unwrap_or_else(|| "item".to_string());
                let ty_lbl = ty_ref
                    .as_ref()
                    .map(|(id, conj)| {
                        format!(" : {}{}", if *conj { "~" } else { "" }, id.short_name())
                    })
                    .unwrap_or_default();
                features.push(format!("{dir_prefix}{kw}{name}{ty_lbl}"));
                if usage.kind == UsageKind::Ref {
                    if let Some(sub_body) = usage.body.as_deref() {
                        if !sub_body.is_empty() {
                            extract_generic_body_members(
                                file,
                                &def_id.child(&name),
                                sub_body,
                                graph,
                            );
                        }
                    }
                }
            }
        }
    }
    extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
    let specializes: Vec<ElementId> = def
        .specializes
        .iter()
        .filter_map(target_ref_to_element_id)
        .collect();
    let doc = extract_doc_from_members(def.body.as_deref());
    graph.port_defs.insert(
        def_id.clone(),
        PortDef {
            id: def_id,
            name,
            specializes,
            direction,
            item_type,
            features,
            nested_ports,
            doc,
            span,
        },
    );
}
