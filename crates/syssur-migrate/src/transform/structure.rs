use super::*;

// Formatting into String is infallible; ignored fmt results below are intentional.

pub(super) fn specializations_suffix(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    current_file: &str,
) -> String {
    let mut parts = Vec::new();
    for gid in &el.general_ids {
        ctx.record_cross_pkg_import(gid, current_file);
        if let Some(qn) = ctx.names.qname.get(gid) {
            parts.push(qn.clone());
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(" :> {}", parts.join(", "))
    }
}

pub(super) fn emit_member(
    ctx: &mut EmitCtx<'_>,
    id: &str,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let Some(el) = ctx.v1.get(id).cloned() else {
        return;
    };
    let qn = ctx.names.qname.get(id).cloned();
    let local_raw = ctx
        .names
        .local_raw
        .get(id)
        .cloned()
        .unwrap_or_else(|| el.name.clone());
    let local_v2 = format_v2_name(&local_raw);

    match el.kind {
        V1Kind::Package | V1Kind::Model => {
            let _ = writeln!(out, "{indent}package {local_v2} {{");
            let next_indent = format!("{indent}    ");
            ctx.emit_migration_source(out, &next_indent, &el);
            for cid in &el.children_ids {
                emit_member(ctx, cid, &next_indent, current_file, out);
            }
            let _ = writeln!(out, "{indent}}}");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Nested package mapped to SysML v2 package",
            );
        }

        V1Kind::Class => {
            if is_interface_block_el(&el) {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "port def",
                        indent,
                        current_file,
                        note: "«InterfaceBlock» mapped to `port def`",
                    },
                    out,
                );
            } else if is_constraint_block_el(&el) {
                emit_constraint_block(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_requirement_el(&el) {
                emit_requirement(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_testcase_el(&el) {
                emit_verification_def(ctx, &el, &local_v2, qn, indent, current_file, out);
            } else if is_block_el(&el) {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "part def",
                        indent,
                        current_file,
                        note: "«Block» mapped to `part def`",
                    },
                    out,
                );
            } else {
                emit_classifier_block(
                    ctx,
                    &el,
                    ClassifierEmitSpec {
                        local_v2: &local_v2,
                        qn,
                        kw: "occurrence def",
                        indent,
                        current_file,
                        note: "Plain UML Class mapped to `occurrence def`",
                    },
                    out,
                );
            }
        }

        V1Kind::DataType | V1Kind::PrimitiveType => {
            let spec = specializations_suffix(ctx, &el, current_file);
            let has_members = !el.children_ids.is_empty() || ctx.options.trace_ids;
            if has_members {
                let _ = writeln!(out, "{indent}attribute def {local_v2}{spec} {{");
                let next_indent = format!("{indent}    ");
                ctx.emit_migration_source(out, &next_indent, &el);
                if let Some(st) = el.stereotype("valuetype") {
                    if let Some(u) = st.tags.get("unit") {
                        let _ = writeln!(
                            out,
                            "{next_indent}doc /* v1 unit: {} */",
                            escape_block_comment(u)
                        );
                    }
                    if let Some(q) = st.tags.get("quantityKind") {
                        let _ = writeln!(
                            out,
                            "{next_indent}doc /* v1 quantityKind: {} */",
                            escape_block_comment(q)
                        );
                    }
                }
                for cid in &el.children_ids {
                    emit_member(ctx, cid, &next_indent, current_file, out);
                }
                let _ = writeln!(out, "{indent}}}");
            } else {
                let _ = writeln!(out, "{indent}attribute def {local_v2}{spec};");
            }
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "«ValueType» / DataType mapped to `attribute def`",
            );
        }

        V1Kind::Signal => {
            let spec = specializations_suffix(ctx, &el, current_file);
            let has_members = !el.children_ids.is_empty() || ctx.options.trace_ids;
            if has_members {
                let _ = writeln!(out, "{indent}item def {local_v2}{spec} {{");
                let next_indent = format!("{indent}    ");
                ctx.emit_migration_source(out, &next_indent, &el);
                for cid in &el.children_ids {
                    emit_member(ctx, cid, &next_indent, current_file, out);
                }
                let _ = writeln!(out, "{indent}}}");
            } else {
                let _ = writeln!(out, "{indent}item def {local_v2}{spec};");
            }
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "UML Signal mapped to `item def`",
            );
        }

        V1Kind::Enumeration => {
            let _ = writeln!(out, "{indent}enum def {local_v2} {{");
            let next_indent = format!("{indent}    ");
            ctx.emit_migration_source(out, &next_indent, &el);
            for cid in &el.children_ids {
                if let Some(lit) = ctx.v1.get(cid).cloned() {
                    if lit.kind == V1Kind::EnumerationLiteral {
                        let l_v2 = format_v2_name(&lit.name);
                        let _ = writeln!(out, "{next_indent}enum {l_v2};");
                        let lit_qn = ctx.names.qname.get(cid).cloned();
                        ctx.push_entry(
                            &lit,
                            MigrationVerdict::Mapped,
                            lit_qn,
                            Some(current_file.to_string()),
                            "EnumerationLiteral mapped to `enum` literal",
                        );
                    }
                }
            }
            let _ = writeln!(out, "{indent}}}");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Enumeration mapped to `enum def`",
            );
        }

        V1Kind::Property => {
            emit_property(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Port => {
            emit_port(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Connector => {
            emit_connector(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::InformationFlow => {
            emit_information_flow(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::Constraint => {
            emit_owned_constraint(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::InstanceSpecification => {
            emit_instance_spec(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Dependency | V1Kind::Abstraction | V1Kind::Realization | V1Kind::Usage => {
            emit_relationship(ctx, &el, qn, indent, current_file, out);
        }

        V1Kind::Comment => {
            if let Some(body) = &el.comment_body {
                let clean = escape_block_comment(body);
                if el.annotated_ids.is_empty() {
                    let _ = writeln!(out, "{indent}doc /* {clean} */");
                } else {
                    let mut targets = Vec::new();
                    for aid in &el.annotated_ids {
                        ctx.record_cross_pkg_import(aid, current_file);
                        if let Some(tqn) = ctx.names.qname.get(aid) {
                            targets.push(tqn.clone());
                        }
                    }
                    if targets.is_empty() {
                        let _ = writeln!(out, "{indent}doc /* {clean} */");
                    } else {
                        let _ = writeln!(
                            out,
                            "{indent}comment about {} /* {clean} */",
                            targets.join(", ")
                        );
                    }
                }
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Approximated,
                    qn,
                    Some(current_file.to_string()),
                    "UML Comment preserved as SysML v2 documentation/commentary",
                );
            } else {
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Skipped,
                    None,
                    Some(current_file.to_string()),
                    "Empty comment skipped",
                );
            }
        }

        V1Kind::Actor => {
            let _ = writeln!(out, "{indent}part def {local_v2};");
            ctx.push_entry(
                &el,
                MigrationVerdict::Mapped,
                qn,
                Some(current_file.to_string()),
                "Actor mapped to `part def` so actor associations can type valid reference ends",
            );
        }

        V1Kind::Operation => {
            crate::behavior_emit::emit_operation(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::StateMachine => {
            crate::behavior_emit::emit_state_machine(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::Activity => {
            crate::behavior_emit::emit_activity(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::UseCase => {
            crate::behavior_emit::emit_use_case(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::Interaction => {
            crate::behavior_emit::emit_interaction(
                ctx,
                &el,
                &local_v2,
                qn,
                indent,
                current_file,
                out,
            );
        }

        V1Kind::Association | V1Kind::AssociationClass => {
            emit_association(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::InformationItem => {
            emit_information_item(ctx, &el, &local_v2, qn, indent, current_file, out);
        }

        V1Kind::CallEvent | V1Kind::SignalEvent | V1Kind::TimeEvent | V1Kind::ChangeEvent => {
            ctx.push_entry(
                &el,
                MigrationVerdict::Skipped,
                None,
                Some(current_file.to_string()),
                "UML Event wrapper resolved directly on referencing state transitions / actions",
            );
        }

        V1Kind::Profile
        | V1Kind::EnumerationLiteral
        | V1Kind::Slot
        | V1Kind::Parameter
        | V1Kind::Region
        | V1Kind::State
        | V1Kind::FinalState
        | V1Kind::Pseudostate
        | V1Kind::Transition
        | V1Kind::Trigger
        | V1Kind::OpaqueBehavior
        | V1Kind::InitialNode
        | V1Kind::ActivityFinalNode
        | V1Kind::FlowFinalNode
        | V1Kind::DecisionNode
        | V1Kind::MergeNode
        | V1Kind::ForkNode
        | V1Kind::JoinNode
        | V1Kind::CallBehaviorAction
        | V1Kind::CallOperationAction
        | V1Kind::OpaqueAction
        | V1Kind::AcceptEventAction
        | V1Kind::SendSignalAction
        | V1Kind::ActivityParameterNode
        | V1Kind::InputPin
        | V1Kind::OutputPin
        | V1Kind::ControlFlow
        | V1Kind::ObjectFlow
        | V1Kind::ActivityPartition
        | V1Kind::Lifeline
        | V1Kind::Message
        | V1Kind::MessageOccurrenceSpecification
        | V1Kind::BehaviorExecutionSpecification
        | V1Kind::CombinedFragment
        | V1Kind::InteractionOperand
        | V1Kind::Include
        | V1Kind::Extend => {
            // Handled within parent behavioral emitters or skipped profiles.
        }

        V1Kind::Other => {
            if el.is_legacy_auxiliary() {
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Skipped,
                    None,
                    Some(current_file.to_string()),
                    format!(
                        "UML4SysML value element `{}` is preserved in the source model and consumed by its owning legacy emitter",
                        el.raw_type
                    ),
                );
            } else {
                ctx.push_entry(
                    &el,
                    MigrationVerdict::Unmapped,
                    None,
                    Some(current_file.to_string()),
                    format!("Unsupported UML element `{}` left unmapped", el.raw_type),
                );
            }
        }
    }
}

fn emit_association(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let mut end_ids: Vec<String> = el.member_end_ids.clone();
    for child_id in &el.children_ids {
        if ctx
            .v1
            .get(child_id)
            .is_some_and(|child| child.is_association_end)
            && !end_ids.contains(child_id)
        {
            end_ids.push(child_id.clone());
        }
    }
    let end_id_set: BTreeSet<&str> = end_ids.iter().map(String::as_str).collect();
    let mut emitted_ends = 0usize;
    let spec = specializations_suffix(ctx, el, current_file);
    let has_body = !end_ids.is_empty() || !el.children_ids.is_empty() || ctx.options.trace_ids;
    if has_body {
        let _ = writeln!(out, "{indent}connection def {local_v2}{spec} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for end_id in &end_ids {
            let Some(end) = ctx.v1.get(end_id) else {
                continue;
            };
            let end_name = format_v2_name(
                ctx.names
                    .local_raw
                    .get(end_id)
                    .map(String::as_str)
                    .unwrap_or(&end.name),
            );
            let type_suffix = ctx
                .type_expr(end, current_file)
                .map(|ty| format!(" : {ty}"))
                .unwrap_or_else(|| " : Base::Anything".to_string());
            let mult = format_multiplicity(end.lower.as_deref(), end.upper.as_deref());
            let _ = writeln!(out, "{next_indent}end {end_name}{mult}{type_suffix};");
            emitted_ends += 1;
            if end.owner_id.as_deref() == Some(el.xmi_id.as_str()) {
                ctx.push_entry_rule(
                    end,
                    "uml:AssociationEnd",
                    MigrationVerdict::Mapped,
                    Some(format!("{local_v2}::{end_name}")),
                    Some(current_file.to_string()),
                    "Association member end represented as a connection definition end",
                );
            }
        }
        for child_id in &el.children_ids {
            if end_id_set.contains(child_id.as_str()) {
                continue;
            }
            emit_member(ctx, child_id, &next_indent, current_file, out);
        }
        let _ = writeln!(out, "{indent}}}");
    } else {
        let _ = writeln!(out, "{indent}connection def {local_v2}{spec};");
    }

    let verdict = if emitted_ends >= 2 {
        MigrationVerdict::Mapped
    } else {
        MigrationVerdict::Approximated
    };
    ctx.push_entry(
        el,
        verdict,
        qn,
        Some(current_file.to_string()),
        if emitted_ends >= 2 {
            "UML Association/AssociationClass represented by a connection definition and typed ends"
        } else {
            "UML Association/AssociationClass represented as a connection definition; member-end metadata was incomplete"
        },
    );
}

fn emit_information_item(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let mut represented = Vec::new();
    for id in &el.represented_ids {
        ctx.record_cross_pkg_import(id, current_file);
        if let Some(target) = ctx.names.qname.get(id) {
            represented.push(target.clone());
        }
    }
    let spec = if represented.is_empty() {
        String::new()
    } else {
        format!(" :> {}", represented.join(", "))
    };
    let has_body = !el.children_ids.is_empty() || ctx.options.trace_ids;
    if has_body {
        let _ = writeln!(out, "{indent}item def {local_v2}{spec} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for child_id in &el.children_ids {
            emit_member(ctx, child_id, &next_indent, current_file, out);
        }
        let _ = writeln!(out, "{indent}}}");
    } else {
        let _ = writeln!(out, "{indent}item def {local_v2}{spec};");
    }
    ctx.push_entry(
        el,
        if represented.len() == el.represented_ids.len() {
            MigrationVerdict::Mapped
        } else {
            MigrationVerdict::Approximated
        },
        qn,
        Some(current_file.to_string()),
        "UML InformationItem represented by an item definition and represented classifiers",
    );
}

pub(super) struct ClassifierEmitSpec<'a> {
    pub(super) local_v2: &'a str,
    pub(super) qn: Option<String>,
    pub(super) kw: &'a str,
    pub(super) indent: &'a str,
    pub(super) current_file: &'a str,
    pub(super) note: &'a str,
}

pub(super) fn emit_classifier_block(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    spec_opts: ClassifierEmitSpec<'_>,
    out: &mut String,
) {
    let ClassifierEmitSpec {
        local_v2,
        qn,
        kw,
        indent,
        current_file,
        note,
    } = spec_opts;
    let abs = if el.is_abstract { "abstract " } else { "" };
    let spec = specializations_suffix(ctx, el, current_file);
    let has_body = !el.children_ids.is_empty() || ctx.options.trace_ids;
    if has_body {
        let _ = writeln!(out, "{indent}{abs}{kw} {local_v2}{spec} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for cid in &el.children_ids {
            emit_member(ctx, cid, &next_indent, current_file, out);
        }
        let _ = writeln!(out, "{indent}}}");
    } else {
        let _ = writeln!(out, "{indent}{abs}{kw} {local_v2}{spec};");
    }
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        note,
    );
}

pub(super) fn emit_constraint_block(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let spec = specializations_suffix(ctx, el, current_file);
    let mut dropped_visibility = false;
    let _ = writeln!(out, "{indent}constraint def {local_v2}{spec} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);

    for cid in &el.children_ids {
        let Some(child) = ctx.v1.get(cid).cloned() else {
            continue;
        };
        if child.kind == V1Kind::Property || child.kind == V1Kind::Port {
            if child.visibility == "private" || child.visibility == "protected" {
                dropped_visibility = true;
            }
            let p_name = format_v2_name(
                ctx.names
                    .local_raw
                    .get(cid)
                    .map(String::as_str)
                    .unwrap_or(&child.name),
            );
            let t_suffix = ctx
                .type_expr(&child, current_file)
                .map(|t| format!(" : {t}"))
                .unwrap_or_else(|| " : ScalarValues::Real".to_string());
            let mult = format_multiplicity(child.lower.as_deref(), child.upper.as_deref());
            let _ = writeln!(out, "{next_indent}in attribute {p_name}{t_suffix}{mult};");
            let cqn = ctx.names.qname.get(cid).cloned();
            ctx.push_entry(
                &child,
                if dropped_visibility {
                    MigrationVerdict::Approximated
                } else {
                    MigrationVerdict::Mapped
                },
                cqn,
                Some(current_file.to_string()),
                if dropped_visibility {
                    "Constraint parameter emitted public `in attribute` (v1 visibility dropped for binding access)"
                } else {
                    "Constraint parameter mapped to `in attribute`"
                },
            );
        } else {
            emit_member(ctx, cid, &next_indent, current_file, out);
        }
    }

    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry(
        el,
        if dropped_visibility {
            MigrationVerdict::Approximated
        } else {
            MigrationVerdict::Mapped
        },
        qn,
        Some(current_file.to_string()),
        "«ConstraintBlock» mapped to `constraint def`",
    );
}

pub(super) fn emit_requirement(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let req_st = el.stereotypes.iter().find(|s| {
        matches!(
            s.canonical_name.as_str(),
            "requirement"
                | "abstractrequirement"
                | "functionalrequirement"
                | "nonfunctionalrequirement"
                | "designconstraint"
                | "interfacerequirement"
                | "performancerequirement"
                | "physicalrequirement"
                | "usabilityrequirement"
                | "extendedrequirement"
        )
    });
    let req_id = req_st
        .and_then(|st| st.tags.get("id"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let req_text = req_st
        .and_then(|st| st.tags.get("text"))
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let id_part = req_id
        .map(|id| format!(" <'{}'>", id.replace('\'', "_")))
        .unwrap_or_default();
    let spec = specializations_suffix(ctx, el, current_file);

    let _ = writeln!(out, "{indent}requirement{id_part} {local_v2}{spec} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);
    if let Some(text) = req_text {
        let _ = writeln!(out, "{next_indent}doc /* {} */", escape_block_comment(text));
    }
    for cid in &el.children_ids {
        emit_member(ctx, cid, &next_indent, current_file, out);
    }
    let _ = writeln!(out, "{indent}}}");

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "«Requirement» mapped to SysML v2 `requirement` usage",
    );
}

pub(super) fn emit_verification_def(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let verified = ctx
        .verify_objectives
        .get(&el.xmi_id)
        .cloned()
        .unwrap_or_default();
    let _ = writeln!(out, "{indent}verification def {local_v2} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);
    if !verified.is_empty() {
        let _ = writeln!(out, "{next_indent}objective {{");
        for (_, req_qn) in &verified {
            let _ = writeln!(out, "{next_indent}    verify {req_qn};");
        }
        let _ = writeln!(out, "{next_indent}}}");
    }
    for cid in &el.children_ids {
        emit_member(ctx, cid, &next_indent, current_file, out);
    }
    let _ = writeln!(out, "{indent}}}");

    ctx.push_entry(
        el,
        MigrationVerdict::Approximated,
        qn,
        Some(current_file.to_string()),
        "«TestCase» mapped to `verification def` (behavioral steps deferred to Phase 5B)",
    );
}

pub(super) fn emit_property(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let owner_is_interface = el
        .owner_id
        .as_deref()
        .and_then(|oid| ctx.v1.get(oid))
        .is_some_and(is_interface_block_el);
    let type_el = el.type_ref.as_deref().and_then(|tid| ctx.v1.get(tid));
    let type_is_block = type_el.is_some_and(is_block_el);
    let type_is_constraint = type_el.is_some_and(is_constraint_block_el);
    let type_is_signal = type_el.is_some_and(|t| t.kind == V1Kind::Signal);
    let type_is_value = type_el.is_some_and(is_value_type_el) || el.type_primitive.is_some();

    let dir_prefix = if let Some(st) = el.stereotype("flowproperty") {
        match st.tags.get("direction").map(String::as_str) {
            Some("in") => "in ",
            Some("out") => "out ",
            Some("inout") => "inout ",
            _ => {
                if owner_is_interface {
                    "inout "
                } else {
                    ""
                }
            }
        }
    } else {
        ""
    };

    let (decl_kw, note) = if type_is_constraint {
        (
            "constraint",
            "ConstraintProperty mapped to `constraint` usage",
        )
    } else if el.has_stereotype("partproperty")
        || (type_is_block && el.aggregation == AggregationKind::Composite)
    {
        ("part", "Composite block Property mapped to `part` usage")
    } else if el.has_stereotype("referenceproperty")
        || (type_is_block && el.aggregation != AggregationKind::Composite)
    {
        (
            "ref part",
            "Reference block Property mapped to `ref part` usage",
        )
    } else if type_is_signal {
        if el.aggregation == AggregationKind::Composite || !dir_prefix.is_empty() {
            ("item", "Signal/FlowProperty mapped to `item` usage")
        } else {
            ("ref item", "Reference Signal Property mapped to `ref item`")
        }
    } else if type_is_value || dir_prefix.is_empty() {
        ("attribute", "Value/DataType Property mapped to `attribute`")
    } else {
        ("item", "FlowProperty mapped to `item` usage")
    };

    let t_str = ctx
        .type_expr(el, current_file)
        .map(|t| format!(" : {t}"))
        .unwrap_or_default();
    let mult = format_multiplicity(el.lower.as_deref(), el.upper.as_deref());

    let mut rel_parts = Vec::new();
    for sid in &el.subsetted_ids {
        ctx.record_cross_pkg_import(sid, current_file);
        if let Some(sq) = ctx.names.qname.get(sid) {
            rel_parts.push(format!(":> {sq}"));
        }
    }
    for rid in &el.redefined_ids {
        ctx.record_cross_pkg_import(rid, current_file);
        if let Some(rq) = ctx.names.qname.get(rid) {
            rel_parts.push(format!(":>> {rq}"));
        }
    }
    let rel_str = if rel_parts.is_empty() {
        String::new()
    } else {
        format!(" {}", rel_parts.join(" "))
    };
    let def_str = el
        .default_value
        .as_deref()
        .map(|d| format!(" = {d}"))
        .unwrap_or_default();

    let _ = writeln!(
        out,
        "{indent}{dir_prefix}{decl_kw} {local_v2}{t_str}{mult}{rel_str}{def_str};"
    );
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        note,
    );
}

pub(super) fn emit_port(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let type_el = el.type_ref.as_deref().and_then(|tid| ctx.v1.get(tid));
    let type_is_block = type_el.is_some_and(is_block_el);
    let conjugated = el.is_conjugated
        || el
            .stereotype("proxyport")
            .and_then(|s| s.tags.get("isConjugated"))
            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        || el
            .stereotype("fullport")
            .and_then(|s| s.tags.get("isConjugated"))
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let mult = format_multiplicity(el.lower.as_deref(), el.upper.as_deref());

    if type_is_block {
        // SysML v2 forbids typing a `port` with a `part def`; FullPorts typed by a Block map to `part`.
        let t_str = ctx
            .type_expr(el, current_file)
            .map(|t| format!(" : {t}"))
            .unwrap_or_default();
        let _ = writeln!(out, "{indent}part {local_v2}{t_str}{mult};");
        ctx.push_entry(
            el,
            MigrationVerdict::Approximated,
            qn,
            Some(current_file.to_string()),
            "«FullPort» typed by a «Block» mapped to `part` usage (SysML v2 ports require `port def` types)",
        );
        return;
    }

    let t_str = ctx
        .type_expr(el, current_file)
        .map(|t| {
            if conjugated {
                format!(" : ~{t}")
            } else {
                format!(" : {t}")
            }
        })
        .unwrap_or_default();
    let _ = writeln!(out, "{indent}port {local_v2}{t_str}{mult};");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        if conjugated {
            "Conjugated Port mapped to `port : ~PortDef`"
        } else {
            "Port mapped to `port` usage"
        },
    );
}
