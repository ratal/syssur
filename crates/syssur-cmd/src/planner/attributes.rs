use super::*;

pub(super) fn plan(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
    let file = cmd.target_file().to_string();
    match cmd {
        SyssurCommand::CreateAttribute {
            owner_name,
            name,
            type_name,
            value_expr,
            ..
        } => {
            let stmt = format_attribute_stmt(
                "        ",
                false,
                name,
                type_name.as_deref(),
                value_expr.as_deref(),
            );
            plan_insert_into_container(
                &file,
                current_text,
                &["part def", "part", "item def", "item"],
                owner_name,
                &stmt,
            )
        }
        SyssurCommand::UpdateAttribute {
            owner_name,
            old_name,
            new_name,
            type_name,
            value_expr,
            ..
        } => update_attribute_edit(
            &file,
            current_text,
            owner_name,
            old_name,
            new_name,
            type_name.as_deref(),
            value_expr.as_deref(),
        ),
        SyssurCommand::DeleteAttribute {
            owner_name,
            attr_name,
            ..
        } => delete_attribute_edit(&file, current_text, owner_name, attr_name),
        SyssurCommand::UpdatePartDefSpecializes {
            def_name,
            specializes,
            ..
        } => update_part_def_specializes_edit(&file, current_text, def_name, specializes),
        SyssurCommand::DeleteSpan { start, end, .. } => {
            delete_span_edit(&file, current_text, *start, *end)
        }
        SyssurCommand::AddPackageImport {
            package_name,
            target,
            is_private,
            ..
        } => add_package_import_edit(&file, current_text, package_name, target, *is_private),
        _ => unreachable!("command routed to the wrong planner family"),
    }
}
