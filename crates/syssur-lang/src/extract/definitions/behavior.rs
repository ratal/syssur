use super::*;

pub(super) fn extract_requirement(ctx: DefinitionContext<'_>) {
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
    let doc = extract_doc_from_members(def.body.as_deref());
    let req_body = extract_requirement_body(file, &def_id, def.body.as_deref(), graph);
    graph.requirements.insert(
        def_id.clone(),
        RequirementNode {
            id: def_id,
            short_id,
            name,
            type_def: None,
            subject: req_body.subject,
            attributes: req_body.attributes,
            assume_constraints: req_body.assume_constraints,
            require_constraints: req_body.require_constraints,
            actors: req_body.actors,
            stakeholders: req_body.stakeholders,
            framed_concerns: req_body.framed_concerns,
            children: req_body.children,
            doc,
            is_usage: false,
            span,
        },
    );
}

pub(super) fn extract_action(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    let doc = extract_doc_from_members(def.body.as_deref());
    let amods = def_modifiers(None, def);
    if amods.is_individual || amods.is_abstract || amods.is_variation || amods.is_variant {
        graph.element_modifiers.insert(def_id.clone(), amods);
    }
    extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
    let (children, params, return_param) =
        extract_action_body(file, &def_id, def.body.as_deref(), graph);
    let specializes: Vec<ElementId> = def
        .specializes
        .iter()
        .filter_map(target_ref_to_element_id)
        .collect();
    graph.actions.insert(
        def_id.clone(),
        ActionNode {
            id: def_id,
            name,
            kind: ActionNodeKind::Action,
            is_def: true,
            type_def: None,
            specializes,
            params,
            detail: None,
            return_param,
            doc,
            children,
            span,
        },
    );
}

pub(super) fn extract_state(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
    let doc = extract_doc_from_members(def.body.as_deref());
    extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
    let st_body = extract_state_body(file, &def_id, def.body.as_deref(), graph);
    let specializes: Vec<ElementId> = def
        .specializes
        .iter()
        .filter_map(target_ref_to_element_id)
        .collect();
    graph.states.insert(
        def_id.clone(),
        StateNode {
            id: def_id,
            name,
            is_def: true,
            type_def: None,
            specializes,
            is_parallel: def.is_parallel,
            entry_action: st_body.entry_action,
            do_action: st_body.do_action,
            exit_action: st_body.exit_action,
            owned_features: st_body.owned_features,
            doc,
            children: st_body.children,
            span,
        },
    );
}
