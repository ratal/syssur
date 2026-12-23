use super::*;

pub(super) fn extract_view(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
    let base_views: Vec<ElementId> = def
        .specializes
        .iter()
        .filter_map(target_ref_to_element_id)
        .collect();
    insert_view_def(
        ViewDefInsert {
            file,
            view_id: def_id,
            name,
            is_usage: false,
            base_views,
            body: def.body.as_deref(),
            span,
        },
        graph,
    );
}

pub(super) fn extract_extended(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
    let specializes: Vec<ElementId> = def
        .specializes
        .iter()
        .filter_map(target_ref_to_element_id)
        .collect();
    let doc = extract_doc_from_members(def.body.as_deref());
    let custom_keywords = all_custom_keywords(&def.prefix.metadata);
    let custom_keyword = custom_keywords.first().cloned();
    extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
    if let Some(body) = &def.body {
        extract_body_verifications(file, &def_id, body, graph);
    }
    let (members, result_expr) =
        extract_element_body_summary(SysmlElementKind::Occurrence, def.body.as_deref());
    graph.generic_elements.insert(
        def_id.clone(),
        SysmlElement {
            id: def_id,
            name,
            kind: SysmlElementKind::Occurrence,
            is_def: true,
            short_id,
            type_ref: None,
            specializes,
            doc,
            is_anonymous: false,
            annotated_elements: vec![],
            locale: None,
            language: None,
            custom_keyword,
            custom_keywords,
            members,
            result_expr,
            span,
        },
    );
}

pub(super) fn extract_generic(ctx: DefinitionContext<'_>, other_kind: DefKind) {
    let DefinitionContext {
        file,
        scope,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    if let Some(elem_kind) = map_def_kind(other_kind) {
        let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
        let specializes: Vec<ElementId> = def
            .specializes
            .iter()
            .filter_map(target_ref_to_element_id)
            .collect();
        let doc = extract_doc_from_members(def.body.as_deref());
        let custom_keywords = all_custom_keywords(&def.prefix.metadata);
        let custom_keyword = custom_keywords.first().cloned();
        if other_kind == DefKind::Metadata {
            extract_semantic_metadata_def(
                &def_id,
                &name,
                short_id.clone(),
                &specializes,
                def.body.as_deref(),
                span.clone(),
                graph,
            );
        }
        extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
        if let Some(body) = &def.body {
            extract_body_verifications(file, &def_id, body, graph);
            if matches!(other_kind, DefKind::Occurrence | DefKind::Individual) {
                let seq = extract_sequence_body(file, &def_id, body);
                let has_sequence = !seq.messages.is_empty()
                    || !seq.orders.is_empty()
                    || !seq.gates.is_empty()
                    || seq.lifelines.iter().any(|l| !l.events.is_empty());
                if has_sequence {
                    graph.sequences.insert(
                        def_id.clone(),
                        SequenceNode {
                            id: def_id.clone(),
                            name: name.clone(),
                            is_def: true,
                            doc: doc.clone(),
                            lifelines: seq.lifelines,
                            messages: seq.messages,
                            orders: seq.orders,
                            gates: seq.gates,
                            span: span.clone(),
                        },
                    );
                }
            }
            if elem_kind == SysmlElementKind::AnalysisCase {
                extract_trade_study(
                    file,
                    &def_id,
                    &name,
                    def.specializes
                        .first()
                        .and_then(target_ref_to_element_id)
                        .as_ref(),
                    Some(body),
                    span.clone(),
                    graph,
                );
            }
            if matches!(
                elem_kind,
                SysmlElementKind::UseCase
                    | SysmlElementKind::Case
                    | SysmlElementKind::AnalysisCase
                    | SysmlElementKind::VerificationCase
                    | SysmlElementKind::Concern
                    | SysmlElementKind::Viewpoint
                    | SysmlElementKind::Occurrence
                    | SysmlElementKind::Item
                    | SysmlElementKind::Timeslice
                    | SysmlElementKind::Snapshot
            ) {
                extract_generic_body_members(file, &def_id, body, graph);
            }
        }
        let (members, result_expr) = extract_element_body_summary(elem_kind, def.body.as_deref());
        if other_kind == DefKind::Connection {
            let owner_scope = scope.cloned().unwrap_or_else(|| ElementId::new(""));
            graph
                .connections
                .extend(crate::extract::structure::build_connection_def_edges(
                    &owner_scope,
                    &def_id,
                    &name,
                    def.body.as_deref(),
                    span.clone(),
                ));
        }
        graph.generic_elements.insert(
            def_id.clone(),
            SysmlElement {
                id: def_id,
                name,
                kind: elem_kind,
                is_def: true,
                short_id,
                type_ref: None,
                specializes,
                doc,
                is_anonymous: false,
                annotated_elements: vec![],
                locale: None,
                language: None,
                custom_keyword,
                custom_keywords,
                members,
                result_expr,
                span,
            },
        );
    }
}
