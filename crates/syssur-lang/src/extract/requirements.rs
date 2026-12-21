use crate::ast_util::{
    extract_doc_from_members, extract_usage_ref_target, extract_usage_specializes, first_type_ref,
    format_expr, format_owned_part_feature, format_param_usage, format_req_constraint_line,
    target_ref_display, target_ref_to_element_id, usage_modifiers, usage_name,
};
use crate::extract::behavior::{extract_action_body, extract_state_body};
use crate::extract::metadata::{
    extract_metadata_usage, extract_nested_metadata_from_body, extract_prefix_metadata,
    insert_metadata_element_if_anchored,
};
use crate::extract::structure::{build_attribute_usage, build_connection_edges};
use sysmlv2_syntax::ast::{
    DefKind, FeatureSpecialization, Member, MemberKind, RequirementConstraintKind, Usage,
    UsageDetail, UsageKind,
};
use syssur_model::{
    ActionNode, ActionNodeKind, AttributeUsage, DefinitionGraph, ElementId, RelationshipKind,
    RequirementNode, RequirementSubject, Span, StateNode, TraceLink,
};

pub(crate) fn extract_body_verifications(
    file: &str,
    owner: &ElementId,
    body: &[Member],
    graph: &mut DefinitionGraph,
) {
    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::RequirementVerification(u) => {
                extract_verify_usage(Some(owner), u, mspan, graph);
            }
            MemberKind::Objective(obj) => {
                if let Some(obj_body) = &obj.body {
                    extract_body_verifications(file, owner, obj_body, graph);
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn extract_verify_usage(
    owner: Option<&ElementId>,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let req = usage
        .declaration
        .specializations
        .iter()
        .find_map(|spec| match spec {
            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
            FeatureSpecialization::Subsets(targets) => {
                targets.first().and_then(target_ref_to_element_id)
            }
            FeatureSpecialization::TypedBy(refs) => refs
                .first()
                .and_then(|tr| target_ref_to_element_id(&tr.target)),
            _ => None,
        })
        .or_else(|| usage_name(usage).map(ElementId::new));
    if let Some(req_id) = req {
        let verifier = owner
            .map(|o| o.short_name().to_string())
            .unwrap_or_else(|| "Verification".to_string());
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Verify,
            requirement: req_id,
            target: verifier,
            is_asserted: false,
            is_negated: false,
            span,
        });
    }
}

pub(crate) fn collect_nested_part_satisfies(
    file: &str,
    part_id: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) {
    let Some(members) = body else {
        return;
    };
    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        if let MemberKind::Usage(u) = &m.kind {
            match u.kind {
                UsageKind::Satisfy => extract_satisfy_usage(part_id, u, mspan, graph),
                UsageKind::Connection
                | UsageKind::Interface
                | UsageKind::Flow
                | UsageKind::SuccessionFlow
                | UsageKind::Allocation
                | UsageKind::Binding
                | UsageKind::Extended => {
                    graph
                        .connections
                        .extend(build_connection_edges(part_id, u, mspan));
                }
                UsageKind::Part => {
                    if let Some(pname) = usage_name(u) {
                        collect_nested_part_satisfies(
                            file,
                            &part_id.child(&pname),
                            u.body.as_deref(),
                            graph,
                        );
                    }
                }
                UsageKind::Exhibit | UsageKind::State => {
                    let sname = usage_name(u).or_else(|| {
                        first_type_ref(u)
                            .map(|(id, _)| id.short_name().to_string())
                            .or_else(|| {
                                extract_usage_ref_target(u).map(|id| id.short_name().to_string())
                            })
                    });
                    if let Some(sname) = sname {
                        let sid = part_id.child(&sname);
                        let doc = extract_doc_from_members(u.body.as_deref());
                        let type_def = first_type_ref(u)
                            .map(|(id, _)| id)
                            .or_else(|| extract_usage_ref_target(u));
                        let st_body = extract_state_body(file, &sid, u.body.as_deref(), graph);
                        graph.states.insert(
                            sid.clone(),
                            StateNode {
                                id: sid,
                                name: sname,
                                is_def: false,
                                type_def,
                                specializes: extract_usage_specializes(u),
                                is_parallel: u.is_parallel,
                                entry_action: st_body.entry_action,
                                do_action: st_body.do_action,
                                exit_action: st_body.exit_action,
                                owned_features: st_body.owned_features,
                                doc,
                                children: st_body.children,
                                span: mspan,
                            },
                        );
                    }
                }
                UsageKind::Perform | UsageKind::Action
                    if u.body.as_ref().is_some_and(|b| !b.is_empty()) =>
                {
                    if let Some(aname) = usage_name(u) {
                        let aid = part_id.child(&aname);
                        extract_prefix_metadata(&u.prefix.metadata, &aid, &mspan, graph);
                        extract_nested_metadata_from_body(&aid, u.body.as_deref(), file, graph);
                        let doc = extract_doc_from_members(u.body.as_deref());
                        let type_def = first_type_ref(u).map(|(id, _)| id);
                        let (children, params, return_param) =
                            extract_action_body(file, &aid, u.body.as_deref(), graph);
                        graph.actions.insert(
                            aid.clone(),
                            ActionNode {
                                id: aid,
                                name: aname,
                                kind: if u.kind == UsageKind::Perform {
                                    ActionNodeKind::Perform
                                } else {
                                    ActionNodeKind::Action
                                },
                                is_def: false,
                                type_def,
                                specializes: vec![],
                                params,
                                detail: None,
                                return_param,
                                doc,
                                children,
                                span: mspan,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

pub(crate) struct ExtractedReqBody {
    pub(crate) subject: Option<RequirementSubject>,
    pub(crate) attributes: Vec<AttributeUsage>,
    pub(crate) assume_constraints: Vec<String>,
    pub(crate) require_constraints: Vec<String>,
    pub(crate) actors: Vec<String>,
    pub(crate) stakeholders: Vec<String>,
    pub(crate) framed_concerns: Vec<ElementId>,
    pub(crate) children: Vec<ElementId>,
}

pub(crate) fn extract_requirement_body(
    file: &str,
    owner_req: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> ExtractedReqBody {
    let Some(members) = body else {
        return ExtractedReqBody {
            subject: None,
            attributes: Vec::new(),
            assume_constraints: Vec::new(),
            require_constraints: Vec::new(),
            actors: Vec::new(),
            stakeholders: Vec::new(),
            framed_concerns: Vec::new(),
            children: Vec::new(),
        };
    };
    let mut subject: Option<RequirementSubject> = None;
    let mut attributes = Vec::new();
    let mut assume_constraints = Vec::new();
    let mut require_constraints = Vec::new();
    let mut actors = Vec::new();
    let mut stakeholders = Vec::new();
    let mut framed_concerns = Vec::new();
    let mut children = Vec::new();

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if subject.is_none() {
                    if let Some(sname) = usage_name(u) {
                        subject = Some(RequirementSubject {
                            name: sname,
                            type_def: first_type_ref(u).map(|(id, _)| id),
                            value_expr: u.value.as_ref().map(|v| format_expr(&v.expr)),
                            span: mspan,
                        });
                    }
                }
            }
            MemberKind::Actor(u) => {
                if let Some(lbl) = format_param_usage(u) {
                    actors.push(lbl);
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(lbl) = format_param_usage(u) {
                    stakeholders.push(lbl);
                }
            }
            MemberKind::FramedConcern(u) => {
                if let Some(cid) = first_type_ref(u)
                    .map(|(id, _)| id)
                    .or_else(|| extract_usage_ref_target(u))
                    .or_else(|| usage_name(u).map(ElementId::new))
                {
                    framed_concerns.push(cid);
                }
                if u.body.as_deref().is_some_and(|b| !b.is_empty()) {
                    super::extract_generic_body_members(
                        file,
                        owner_req,
                        std::slice::from_ref(m),
                        graph,
                    );
                }
            }
            MemberKind::RequirementConstraint { kind, usage } => {
                let prefix = match kind {
                    RequirementConstraintKind::Assumption => "assume",
                    RequirementConstraintKind::Requirement => "require",
                };
                let line = format_req_constraint_line(prefix, usage);
                match kind {
                    RequirementConstraintKind::Assumption => assume_constraints.push(line),
                    RequirementConstraintKind::Requirement => require_constraints.push(line),
                }
            }
            MemberKind::Usage(u) => match u.kind {
                UsageKind::Attribute => {
                    if let Some(attr) = build_attribute_usage(owner_req, u, mspan) {
                        attributes.push(attr);
                    }
                }
                UsageKind::Requirement => {
                    if let Some(name) = usage_name(u) {
                        let child_id = owner_req.child(&name);
                        let short_id = u
                            .declaration
                            .id
                            .short_name
                            .as_ref()
                            .map(|n| n.value.clone());
                        let doc = extract_doc_from_members(u.body.as_deref());
                        let type_def = first_type_ref(u).map(|(id, _)| id);
                        graph
                            .element_modifiers
                            .insert(child_id.clone(), usage_modifiers(m.visibility, u));
                        extract_prefix_metadata(&u.prefix.metadata, &child_id, &mspan, graph);
                        let child_body =
                            extract_requirement_body(file, &child_id, u.body.as_deref(), graph);
                        graph.requirements.insert(
                            child_id.clone(),
                            RequirementNode {
                                id: child_id.clone(),
                                short_id,
                                name,
                                type_def,
                                subject: child_body.subject,
                                attributes: child_body.attributes,
                                assume_constraints: child_body.assume_constraints,
                                require_constraints: child_body.require_constraints,
                                actors: child_body.actors,
                                stakeholders: child_body.stakeholders,
                                framed_concerns: child_body.framed_concerns,
                                children: child_body.children,
                                doc,
                                is_usage: true,
                                span: mspan,
                            },
                        );
                        children.push(child_id);
                    }
                }
                UsageKind::AssertConstraint => {
                    if let Some(line) = format_owned_part_feature(u) {
                        require_constraints.push(line);
                    }
                }
                UsageKind::Metadata => {
                    extract_metadata_usage(owner_req, u, mspan.clone(), graph);
                    insert_metadata_element_if_anchored(owner_req, u, mspan, graph);
                }
                UsageKind::Satisfy => {
                    extract_satisfy_usage(owner_req, u, mspan, graph);
                }
                UsageKind::Concern => {
                    super::extract_top_level_usage(
                        file,
                        Some(owner_req),
                        m.visibility,
                        u,
                        mspan,
                        graph,
                    );
                }
                _ => {}
            },
            MemberKind::Definition(nested_def) => {
                super::extract_definition(
                    file,
                    Some(owner_req),
                    m.visibility,
                    nested_def,
                    mspan,
                    graph,
                );
                if nested_def.kind == DefKind::Requirement {
                    if let Some(n) = nested_def
                        .id
                        .name
                        .as_ref()
                        .or(nested_def.id.short_name.as_ref())
                        .map(|id| id.value.clone())
                    {
                        children.push(owner_req.child(&n));
                    }
                }
            }
            _ => {}
        }
    }

    ExtractedReqBody {
        subject,
        attributes,
        assume_constraints,
        require_constraints,
        actors,
        stakeholders,
        framed_concerns,
        children,
    }
}

pub(crate) fn extract_satisfy_usage(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let req = usage
        .declaration
        .specializations
        .iter()
        .find_map(|spec| match spec {
            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
            FeatureSpecialization::Subsets(targets) => {
                targets.first().and_then(target_ref_to_element_id)
            }
            FeatureSpecialization::TypedBy(refs) => refs
                .first()
                .and_then(|tr| target_ref_to_element_id(&tr.target)),
            _ => None,
        })
        .or_else(|| usage_name(usage).map(ElementId::new));
    if let (
        Some(req_id),
        UsageDetail::Satisfy {
            asserted,
            negated,
            by,
        },
    ) = (req, &usage.detail)
    {
        let target = by
            .as_ref()
            .map(target_ref_display)
            .unwrap_or_else(|| owner.short_name().to_string());
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Satisfy,
            requirement: req_id.clone(),
            target,
            is_asserted: *asserted,
            is_negated: *negated,
            span: span.clone(),
        });
        if let Some(body) = usage.body.as_deref() {
            let resolved_req_opt = graph.resolve_requirement(&req_id).map(|r| r.id.clone());
            let scope_base = resolved_req_opt.as_ref().unwrap_or(owner);
            for m in body {
                if let MemberKind::Usage(u) = &m.kind {
                    if u.kind == UsageKind::Requirement {
                        if let Some(rname) = usage_name(u) {
                            let child_id = scope_base.child(&rname);
                            let mspan =
                                Span::new(&span.file, m.span.start as usize, m.span.end as usize);
                            let rbody = extract_requirement_body(
                                &span.file,
                                &child_id,
                                u.body.as_deref(),
                                graph,
                            );
                            let child_id_clone = child_id.clone();
                            graph.requirements.insert(
                                child_id.clone(),
                                RequirementNode {
                                    id: child_id,
                                    short_id: u
                                        .declaration
                                        .id
                                        .short_name
                                        .as_ref()
                                        .map(|n| n.value.clone()),
                                    name: rname,
                                    type_def: first_type_ref(u).map(|(id, _)| id),
                                    subject: rbody.subject,
                                    attributes: rbody.attributes,
                                    assume_constraints: rbody.assume_constraints,
                                    require_constraints: rbody.require_constraints,
                                    actors: rbody.actors,
                                    stakeholders: rbody.stakeholders,
                                    framed_concerns: rbody.framed_concerns,
                                    children: rbody.children,
                                    doc: extract_doc_from_members(u.body.as_deref()),
                                    is_usage: true,
                                    span: mspan,
                                },
                            );
                            if let Some(resolved_req_id) = &resolved_req_opt {
                                if let Some(parent_req) =
                                    graph.requirements.get_mut(resolved_req_id)
                                {
                                    if !parent_req.children.contains(&child_id_clone) {
                                        parent_req.children.push(child_id_clone);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
