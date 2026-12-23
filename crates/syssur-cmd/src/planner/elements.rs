use super::*;

pub(super) fn plan(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
    let file = cmd.target_file().to_string();
    match cmd {
        SyssurCommand::RenameElement {
            old_name, new_name, ..
        } => {
            let replaced = replace_sysml_name_tokens(current_text, old_name, new_name);
            Ok(TextEdit {
                file,
                start: 0,
                end: current_text.len(),
                replacement: replaced,
            })
        }
        SyssurCommand::UpdateElementDoc {
            element_name,
            new_doc,
            ..
        } => update_element_doc_edit(&file, current_text, element_name, new_doc),
        SyssurCommand::UpdateElementShortId {
            element_name,
            new_short_id,
            ..
        } => update_element_short_id_edit(&file, current_text, element_name, new_short_id),
        SyssurCommand::UpdateSuccessionGuard {
            source,
            target,
            new_guard,
            ..
        } => update_succession_guard_edit(&file, current_text, source, target, new_guard),
        SyssurCommand::UpdatePartUsageType {
            part_name,
            new_type,
            multiplicity,
            ..
        } => update_part_type_edit(&file, current_text, part_name, new_type, *multiplicity),
        SyssurCommand::DeleteElement {
            kind_hint, name, ..
        } => delete_element_edit(&file, current_text, kind_hint.as_deref(), name),
        SyssurCommand::CreateSysmlElement {
            container,
            keyword,
            name,
            is_def,
            specializes,
            type_ref,
            doc,
            ..
        } => create_sysml_element_edit(
            &file,
            current_text,
            &SysmlElementSpec {
                container,
                keyword,
                name,
                is_def: *is_def,
                specializes: specializes.as_deref(),
                type_ref: type_ref.as_deref(),
                doc: doc.as_deref(),
            },
        ),
        SyssurCommand::CreateStateTransition {
            owner_state,
            source,
            target,
            trigger,
            guard,
            effect,
            ..
        } => {
            let src = format_endpoint(source);
            let dst = format_endpoint(target);
            let trig = trigger
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|t| format!(" accept {t}"))
                .unwrap_or_default();
            let grd = guard
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|g| format!(" if {g}"))
                .unwrap_or_default();
            let eff = effect
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|e| format!(" do {e}"))
                .unwrap_or_default();
            let stmt = format!("        transition first {src}{trig}{grd}{eff} then {dst};\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["state def", "state", "package"],
                owner_state,
                &stmt,
            )
        }
        SyssurCommand::CreateRelationship {
            owner_scope,
            kind,
            source,
            target,
            label,
            guard,
            ..
        } => create_relationship_edit(
            &file,
            current_text,
            &RelationshipSpec {
                owner_scope,
                kind,
                source,
                target,
                label: label.as_deref(),
                guard: guard.as_deref(),
            },
        ),
        SyssurCommand::ToggleModifier {
            element_name,
            modifier,
            ..
        } => toggle_modifier_edit(&file, current_text, element_name, modifier),
        SyssurCommand::SetVisibility {
            element_name,
            visibility,
            ..
        } => set_visibility_edit(&file, current_text, element_name, visibility.as_deref()),
        SyssurCommand::SetDirection {
            owner_name,
            element_name,
            direction,
            ..
        } => set_direction_edit(
            &file,
            current_text,
            owner_name.as_deref(),
            element_name,
            direction.as_deref(),
        ),
        SyssurCommand::TogglePortConjugation {
            owner_name,
            port_name,
            ..
        } => toggle_port_conjugation_edit(&file, current_text, owner_name.as_deref(), port_name),
        SyssurCommand::ToggleDefUsage { element_name, .. } => {
            toggle_def_usage_edit(&file, current_text, element_name)
        }
        SyssurCommand::ChangeElementKind {
            element_name,
            new_keyword,
            ..
        } => change_element_kind_edit(&file, current_text, element_name, new_keyword),
        SyssurCommand::ExtractDefinition {
            package,
            usage_name,
            def_name,
            ..
        } => extract_definition_edit(&file, current_text, package, usage_name, def_name),
        SyssurCommand::MoveElementToPackage {
            element_name,
            target_package,
            ..
        } => move_element_to_package_edit(&file, current_text, element_name, target_package),
        SyssurCommand::SetFeatureValue {
            element_name,
            value_expr,
            ..
        } => set_feature_value_edit(&file, current_text, element_name, value_expr),
        SyssurCommand::UpdateTransition {
            source,
            target,
            trigger,
            guard,
            effect,
            ..
        } => update_transition_edit(&file, current_text, source, target, trigger, guard, effect),
        _ => unreachable!("command routed to the wrong planner family"),
    }
}
