use super::*;

// Formatting into String is infallible; ignored fmt results below are intentional.

pub(super) fn format_connector_end(ctx: &EmitCtx<'_>, end: &V1ConnectorEnd) -> Option<String> {
    let role_name = end
        .role_id
        .as_deref()
        .and_then(|rid| ctx.names.local_raw.get(rid))
        .map(|r| format_v2_name(r))?;
    if let Some(pwp) = end
        .part_with_port_id
        .as_deref()
        .and_then(|pid| ctx.names.local_raw.get(pid))
        .map(|p| format_v2_name(p))
    {
        Some(format!("{pwp}.{role_name}"))
    } else {
        Some(role_name)
    }
}

pub(super) fn emit_connector(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let ends: Vec<String> = el
        .connector_ends
        .iter()
        .filter_map(|e| format_connector_end(ctx, e))
        .collect();
    if ends.len() < 2 {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Connector had fewer than 2 resolvable ends",
        );
        return;
    }
    let name_part = if el.name.is_empty() {
        String::new()
    } else {
        format!(" {}", format_v2_name(&el.name))
    };
    if el.has_stereotype("bindingconnector") {
        let _ = writeln!(out, "{indent}bind {} = {};", ends[0], ends[1]);
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "«BindingConnector» mapped to `bind`",
        );
    } else {
        let _ = writeln!(
            out,
            "{indent}connection{name_part} connect {} to {};",
            ends[0], ends[1]
        );
        ctx.push_entry(
            el,
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "Connector mapped to `connection ... connect ... to ...`",
        );
    }
}

pub(super) fn emit_information_flow(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let Some(src_id) = el.info_source_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "InformationFlow missing informationSource",
        );
        return;
    };
    let Some(dst_id) = el.info_target_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "InformationFlow missing informationTarget",
        );
        return;
    };
    ctx.record_cross_pkg_import(src_id, current_file);
    ctx.record_cross_pkg_import(dst_id, current_file);
    let src_name = ctx
        .names
        .local_raw
        .get(src_id)
        .map(|s| format_v2_name(s))
        .unwrap_or_else(|| format_v2_name(src_id));
    let dst_name = ctx
        .names
        .local_raw
        .get(dst_id)
        .map(|s| format_v2_name(s))
        .unwrap_or_else(|| format_v2_name(dst_id));

    let of_part = el
        .conveyed_ids
        .first()
        .and_then(|cid| {
            ctx.record_cross_pkg_import(cid, current_file);
            ctx.names.qname.get(cid)
        })
        .map(|c| format!("of {c} "))
        .unwrap_or_default();

    let _ = writeln!(out, "{indent}flow {of_part}from {src_name} to {dst_name};");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "InformationFlow mapped to SysML v2 `flow`",
    );
}

pub(super) fn emit_owned_constraint(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let name_part = if el.name.is_empty() {
        String::new()
    } else {
        format!(" {local_v2}")
    };
    if let Some(expr) = el
        .constraint_expr
        .as_deref()
        .and_then(crate::behavior_emit::sanitize_guard_expr)
    {
        let _ = writeln!(out, "{indent}assert constraint{name_part} {{ {expr} }}");
        ctx.push_entry_rule(
            el,
            "uml:Constraint.expression",
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "Owned UML Constraint expression mapped to an assert-constraint result expression",
        );
        return;
    }

    let fallback = el
        .constraint_expr
        .as_deref()
        .filter(|expr| !expr.trim().is_empty())
        .unwrap_or("source constraint has no specification");
    let _ = writeln!(out, "{indent}assert constraint{name_part} {{");
    let _ = writeln!(
        out,
        "{indent}    rep language \"OCL\" /* {} */",
        escape_block_comment(fallback)
    );
    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry_rule(
        el,
        "uml:Constraint.textual",
        MigrationVerdict::Approximated,
        qn,
        Some(current_file.to_string()),
        "Constraint expression outside the accepted SysML v2 subset preserved as a TextualRepresentation",
    );
}

pub(super) fn emit_instance_spec(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let first_cls_id = el.classifier_ids.first().cloned();
    let cls_el = first_cls_id.as_deref().and_then(|cid| ctx.v1.get(cid));
    let (kw, is_subset) = if let Some(c) = cls_el {
        if is_interface_block_el(c) {
            ("port", false)
        } else if is_constraint_block_el(c) {
            ("constraint", false)
        } else if is_value_type_el(c) {
            ("attribute", false)
        } else if c.kind == V1Kind::Signal {
            ("item", false)
        } else if is_requirement_el(c) {
            ("requirement", true)
        } else if c.kind == V1Kind::Actor {
            ("part", true)
        } else if is_block_el(c) {
            ("part", false)
        } else {
            ("occurrence", false)
        }
    } else {
        ("part", false)
    };

    let type_rel = first_cls_id
        .as_deref()
        .and_then(|cid| {
            ctx.record_cross_pkg_import(cid, current_file);
            ctx.names.qname.get(cid)
        })
        .map(|cq| {
            if is_subset {
                format!(" :> {cq}")
            } else {
                format!(" : {cq}")
            }
        })
        .unwrap_or_default();

    let slot_children: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .filter(|c| c.kind == V1Kind::Slot)
        .collect();

    if slot_children.is_empty() && !ctx.options.trace_ids {
        let _ = writeln!(out, "{indent}{kw} {local_v2}{type_rel};");
    } else {
        let _ = writeln!(out, "{indent}{kw} {local_v2}{type_rel} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, el);
        for slot in &slot_children {
            let Some(feat_id) = &slot.defining_feature_id else {
                continue;
            };
            let feat_el = ctx.v1.get(feat_id);
            let feat_name = ctx
                .names
                .local_raw
                .get(feat_id)
                .map(|s| format_v2_name(s))
                .unwrap_or_else(|| format_v2_name(feat_id));
            let slot_kw = if feat_el.is_some_and(|f| {
                f.type_ref
                    .as_deref()
                    .and_then(|t| ctx.v1.get(t))
                    .is_some_and(is_block_el)
            }) {
                "part"
            } else {
                "attribute"
            };
            let vals: Vec<String> = slot
                .slot_values
                .iter()
                .map(|v| match v {
                    V1SlotValue::Literal(lit) => lit.clone(),
                    V1SlotValue::InstanceRef(iid) => {
                        ctx.record_cross_pkg_import(iid, current_file);
                        ctx.names
                            .qname
                            .get(iid)
                            .cloned()
                            .unwrap_or_else(|| format_v2_name(iid))
                    }
                })
                .collect();
            if vals.is_empty() {
                let _ = writeln!(out, "{next_indent}{slot_kw} :>> {feat_name};");
            } else if vals.len() == 1 {
                let _ = writeln!(out, "{next_indent}{slot_kw} :>> {feat_name} = {};", vals[0]);
            } else {
                let _ = writeln!(
                    out,
                    "{next_indent}{slot_kw} :>> {feat_name} = ({});",
                    vals.join(", ")
                );
            }
        }
        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "InstanceSpecification mapped to usage with nested `:>>` slot values",
    );
}

pub(super) fn emit_relationship(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    if ctx.embedded_verify_ids.contains(&el.xmi_id) {
        ctx.push_entry_rule(
            el,
            "sysml:Verify.embedded",
            MigrationVerdict::Mapped,
            qn,
            Some(current_file.to_string()),
            "«Verify» embedded inside TestCase `verification def objective { verify ...; }`",
        );
        return;
    }

    let Some(client_id) = el.client_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship missing client reference",
        );
        return;
    };
    let Some(supp_id) = el.supplier_ids.first() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship missing supplier reference",
        );
        return;
    };

    ctx.record_cross_pkg_import(client_id, current_file);
    ctx.record_cross_pkg_import(supp_id, current_file);
    let Some(client_qn) = ctx.names.qname.get(client_id).cloned() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship client element not in model",
        );
        return;
    };
    let Some(supp_qn) = ctx.names.qname.get(supp_id).cloned() else {
        ctx.push_entry(
            el,
            MigrationVerdict::Unmapped,
            None,
            Some(current_file.to_string()),
            "Relationship supplier element not in model",
        );
        return;
    };

    if el.has_stereotype("satisfy") {
        let _ = writeln!(out, "{indent}satisfy {supp_qn} by {client_qn};");
        ctx.push_entry_rule(
            el,
            "sysml:Satisfy",
            MigrationVerdict::Mapped,
            Some(format!("satisfy {supp_qn} by {client_qn}")),
            Some(current_file.to_string()),
            "«Satisfy» mapped to `satisfy ... by ...`",
        );
    } else if el.has_stereotype("allocate") {
        let relation_name = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let client_is_feature = ctx.v1.get(client_id).is_some_and(v1_endpoint_is_feature);
        let supplier_is_feature = ctx.v1.get(supp_id).is_some_and(v1_endpoint_is_feature);
        if client_is_feature && supplier_is_feature {
            let _ = writeln!(
                out,
                "{indent}allocation{relation_name} allocate {client_qn} to {supp_qn};"
            );
            ctx.push_entry_rule(
                el,
                "sysml:Allocate",
                MigrationVerdict::Mapped,
                Some(format!("allocate {client_qn} to {supp_qn}")),
                Some(current_file.to_string()),
                "«Allocate» mapped to a native allocation usage between feature usages",
            );
        } else {
            let _ = writeln!(
                out,
                "{indent}#v1allocate dependency{relation_name} from {client_qn} to {supp_qn};"
            );
            ctx.push_entry_rule(
                el,
                "sysml:Allocate.dependency",
                MigrationVerdict::Approximated,
                Some(format!("dependency from {client_qn} to {supp_qn}")),
                Some(current_file.to_string()),
                "«Allocate» with non-feature endpoints retained as a SysMLv1Library-annotated dependency",
            );
        }
    } else if el.has_stereotype("derivereqt") {
        let relation_name = if el.name.is_empty() {
            format!(
                "derive_{}",
                el.xmi_id.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
            )
        } else {
            el.name.clone()
        };
        let relation_name = format_v2_name(&relation_name);
        ctx.used_imports_per_file
            .entry(current_file.to_string())
            .or_default()
            .insert("RequirementDerivation".to_string());
        let _ = writeln!(out, "{indent}#derivation connection {relation_name} {{");
        let _ = writeln!(out, "{indent}    end #original ::> {supp_qn};");
        let _ = writeln!(out, "{indent}    end #derive ::> {client_qn};");
        let _ = writeln!(out, "{indent}}}");
        ctx.push_entry_rule(
            el,
            "sysml:DeriveReqt",
            MigrationVerdict::Mapped,
            Some(format!("{relation_name}: {supp_qn} -> {client_qn}")),
            Some(current_file.to_string()),
            "«DeriveReqt» mapped to a typed derivation connection with original and derived requirement ends",
        );
    } else if el.has_stereotype("trace") {
        let name_part = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let _ = writeln!(
            out,
            "{indent}#trace dependency{name_part} from {client_qn} to {supp_qn};"
        );
        ctx.push_entry_rule(
            el,
            "sysml:Trace",
            MigrationVerdict::Approximated,
            Some(format!("dependency from {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            "«Trace» preserved as endpoint-faithful #trace dependency; trace metadata is nonnormative",
        );
    } else if el.has_stereotype("refine") {
        let name_part = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let _ = writeln!(
            out,
            "{indent}#refinement dependency{name_part} from {client_qn} to {supp_qn};"
        );
        ctx.push_entry_rule(
            el,
            "sysml:Refine",
            MigrationVerdict::Mapped,
            Some(format!("dependency from {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            "«Refine» mapped to #refinement dependency",
        );
    } else if el.has_stereotype("verify") {
        let name_part = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let _ = writeln!(
            out,
            "{indent}#v1verify dependency{name_part} from {client_qn} to {supp_qn};"
        );
        ctx.push_entry_rule(
            el,
            "sysml:Verify.dependency",
            MigrationVerdict::Approximated,
            Some(format!("dependency from {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            "«Verify» with a non-TestCase client retained as annotated dependency; native verify requires a verification owner",
        );
    } else {
        let name_part = if el.name.is_empty() {
            String::new()
        } else {
            format!(" {}", format_v2_name(&el.name))
        };
        let _ = writeln!(
            out,
            "{indent}dependency{name_part} from {client_qn} to {supp_qn};"
        );
        ctx.push_entry_rule(
            el,
            "uml:Dependency",
            MigrationVerdict::Mapped,
            Some(format!("dependency from {client_qn} to {supp_qn}")),
            Some(current_file.to_string()),
            "Dependency/Abstraction mapped to `dependency`",
        );
    }
}

fn v1_endpoint_is_feature(el: &V1Element) -> bool {
    matches!(
        el.kind,
        V1Kind::Property | V1Kind::Port | V1Kind::InstanceSpecification | V1Kind::Lifeline
    )
}
