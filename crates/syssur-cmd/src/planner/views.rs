use super::*;

pub(super) fn plan(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
    let file = cmd.target_file().to_string();
    match cmd {
        SyssurCommand::CreatePackage { name, .. } => {
            let insert_at = current_text.len();
            let prefix = if current_text.ends_with('\n') || current_text.is_empty() {
                ""
            } else {
                "\n"
            };
            let fname = format_sysml_name(name);
            Ok(TextEdit {
                file,
                start: insert_at,
                end: insert_at,
                replacement: format!(
                    "{prefix}\npackage {fname} {{\n    private import StandardViewDefinitions::*;\n}}\n"
                ),
            })
        }
        SyssurCommand::CreateView {
            package,
            name,
            view_kind,
            expose,
            ..
        } => {
            let fname = format_sysml_name(name);
            let mut body_lines = String::new();
            for pat in expose {
                body_lines.push_str(&format!("        expose {pat};\n"));
            }
            let stmt = format!("    view {fname} : {view_kind} {{\n{body_lines}    }}\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["standard library package", "library package", "package"],
                package,
                &stmt,
            )
        }
        SyssurCommand::ExposeInView {
            view_name,
            target_pattern,
            ..
        } => {
            let stmt = format!("        expose {target_pattern};\n");
            plan_insert_into_container(&file, current_text, &["view def", "view"], view_name, &stmt)
        }
        SyssurCommand::RemoveExposeInView {
            view_name,
            target_pattern,
            ..
        } => remove_expose_in_view_edit(&file, current_text, view_name, target_pattern),
        SyssurCommand::AddViewFilter {
            view_name,
            filter_expr,
            ..
        } => add_view_filter_edit(&file, current_text, view_name, filter_expr),
        SyssurCommand::RemoveViewFilter {
            view_name,
            filter_expr,
            ..
        } => remove_view_filter_edit(&file, current_text, view_name, filter_expr),
        SyssurCommand::SetViewRendering {
            view_name,
            rendering,
            ..
        } => set_view_rendering_edit(&file, current_text, view_name, rendering.as_deref()),
        SyssurCommand::SetViewLayout {
            view_name,
            layout_data,
            ..
        } => set_view_layout_edit(&file, current_text, view_name, layout_data.as_deref()),
        SyssurCommand::AddViewSatisfyViewpoint {
            view_name,
            viewpoint,
            ..
        } => add_view_satisfy_viewpoint_edit(&file, current_text, view_name, viewpoint),
        SyssurCommand::RemoveViewSatisfyViewpoint {
            view_name,
            viewpoint,
            ..
        } => remove_view_satisfy_viewpoint_edit(&file, current_text, view_name, viewpoint),
        SyssurCommand::SetViewType {
            view_name,
            is_def,
            base_view,
            ..
        } => set_view_type_edit(
            &file,
            current_text,
            view_name,
            *is_def,
            base_view.as_deref(),
        ),
        _ => unreachable!("command routed to the wrong planner family"),
    }
}
