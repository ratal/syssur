use super::*;

pub(super) fn plan(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
    let file = cmd.target_file().to_string();
    match cmd {
        SyssurCommand::CreatePartDef {
            package,
            name,
            specializes,
            ..
        } => {
            let fname = format_sysml_name(name);
            let spec = specializes
                .as_ref()
                .map(|s| format!(" :> {}", format_sysml_name(s)))
                .unwrap_or_default();
            let stmt = format!("    part def {fname}{spec} {{\n    }}\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["package", "part def", "part"],
                package,
                &stmt,
            )
        }
        SyssurCommand::CreatePartUsage {
            owner_def,
            name,
            type_def,
            ..
        } => {
            let fname = format_sysml_name(name);
            let stmt = if type_def.trim().is_empty() {
                format!("        part {fname};\n")
            } else {
                format!("        part {fname} : {};\n", format_sysml_name(type_def))
            };
            plan_insert_into_container(
                &file,
                current_text,
                &["part def", "part", "package"],
                owner_def,
                &stmt,
            )
        }
        SyssurCommand::CreatePort {
            owner_def,
            name,
            port_def,
            conjugated,
            ..
        } => {
            let fname = format_sysml_name(name);
            let tilde = if *conjugated { "~" } else { "" };
            let stmt = format!(
                "        port {fname} : {tilde}{};\n",
                format_sysml_name(port_def)
            );
            plan_insert_into_container(&file, current_text, &["part def", "part"], owner_def, &stmt)
        }
        SyssurCommand::CreateConnection {
            owner_def,
            source,
            target,
            ..
        } => {
            let stmt = format!("        connect {source} to {target};\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["part def", "part", "package"],
                owner_def,
                &stmt,
            )
        }
        SyssurCommand::CreateInterface {
            owner_def,
            name,
            interface_def,
            source,
            target,
            ..
        } => {
            let fname = format_sysml_name(name);
            let stmt = format!(
                "        interface {fname} : {}\n            connect {source} to {target};\n",
                format_sysml_name(interface_def)
            );
            plan_insert_into_container(
                &file,
                current_text,
                &["part def", "part", "package"],
                owner_def,
                &stmt,
            )
        }
        SyssurCommand::CreateAction {
            container,
            name,
            is_def,
            ..
        } => {
            let fname = format_sysml_name(name);
            let kw = if *is_def { "action def" } else { "action" };
            let stmt = format!("    {kw} {fname} {{\n    }}\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["action def", "action", "package"],
                container,
                &stmt,
            )
        }
        SyssurCommand::CreateControlNode {
            owner_action,
            kind,
            name,
            ..
        } => {
            let stmt = match kind.as_str() {
                "start" => "        first start;\n".to_string(),
                "done" => "        // done terminal\n".to_string(),
                _ => format!("        {kind} {};\n", format_sysml_name(name)),
            };
            plan_insert_into_container(
                &file,
                current_text,
                &["action def", "action"],
                owner_action,
                &stmt,
            )
        }
        SyssurCommand::CreateSuccession {
            owner_action,
            source,
            target,
            guard,
            ..
        } => {
            let src = format_endpoint(source);
            let dst = format_endpoint(target);
            let stmt = match guard.as_deref().map(str::trim).filter(|g| !g.is_empty()) {
                Some(g) => format!("        first {src} if {g} then {dst};\n"),
                None => format!("        first {src} then {dst};\n"),
            };
            plan_insert_into_container(
                &file,
                current_text,
                &["action def", "action"],
                owner_action,
                &stmt,
            )
        }
        SyssurCommand::CreateRequirement {
            package,
            short_id,
            name,
            doc,
            is_usage,
            ..
        } => {
            let kw = if *is_usage {
                "requirement"
            } else {
                "requirement def"
            };
            let fname = format_sysml_name(name);
            let short = short_id
                .as_ref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!("<'{}'> ", s.trim()))
                .unwrap_or_default();
            let stmt = if doc.trim().is_empty() {
                format!("    {kw} {short}{fname} {{\n    }}\n")
            } else {
                format!(
                    "    {kw} {short}{fname} {{\n        doc /* {} */\n    }}\n",
                    doc.trim()
                )
            };
            plan_insert_into_container(&file, current_text, &["package"], package, &stmt)
        }
        SyssurCommand::LinkSatisfy {
            package,
            requirement,
            by_target,
            ..
        } => {
            let req = format_sysml_name(requirement);
            let stmt = format!("    satisfy {req} by {by_target};\n");
            plan_insert_into_container(
                &file,
                current_text,
                &["package", "part def", "part"],
                package,
                &stmt,
            )
        }
        _ => unreachable!("command routed to the wrong planner family"),
    }
}
