//! Unified typed command engine (SolidCraft pattern) translating GUI, CLI,
//! and MCP actions into span-anchored `.sysml` text edits with undo/redo history.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

/// Formats a SysML v2 identifier: bare when `[A-Za-z_][A-Za-z0-9_]*`,
/// single-quoted (`'Doorbell System'`) otherwise.
pub fn format_sysml_name(name: &str) -> String {
    let trimmed = name.trim().trim_matches('\'');
    let mut chars = trimmed.chars();
    let bare_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
    if bare_ok {
        trimmed.to_string()
    } else {
        format!("'{}'", trimmed.replace('\'', "\\'"))
    }
}

/// Formats a possibly dotted/qualified SysML path segment-by-segment so
/// `battery.powerOut` stays `battery.powerOut` rather than `'battery.powerOut'`.
pub fn format_sysml_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.contains("::") {
        trimmed
            .split("::")
            .map(format_sysml_path)
            .collect::<Vec<_>>()
            .join("::")
    } else if trimmed.contains('.') {
        trimmed
            .split('.')
            .map(format_sysml_name)
            .collect::<Vec<_>>()
            .join(".")
    } else {
        format_sysml_name(trimmed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyssurCommand {
    CreatePackage {
        file: String,
        name: String,
    },
    CreateView {
        file: String,
        package: String,
        name: String,
        view_kind: String,
        expose: Vec<String>,
    },
    ExposeInView {
        file: String,
        view_name: String,
        target_pattern: String,
    },
    RemoveExposeInView {
        file: String,
        view_name: String,
        target_pattern: String,
    },
    AddViewFilter {
        file: String,
        view_name: String,
        filter_expr: String,
    },
    RemoveViewFilter {
        file: String,
        view_name: String,
        filter_expr: String,
    },
    SetViewRendering {
        file: String,
        view_name: String,
        rendering: Option<String>,
    },
    SetViewLayout {
        file: String,
        view_name: String,
        layout_data: Option<String>,
    },
    AddViewSatisfyViewpoint {
        file: String,
        view_name: String,
        viewpoint: String,
    },
    RemoveViewSatisfyViewpoint {
        file: String,
        view_name: String,
        viewpoint: String,
    },
    SetViewType {
        file: String,
        view_name: String,
        is_def: bool,
        base_view: Option<String>,
    },
    CreatePartDef {
        file: String,
        package: String,
        name: String,
        specializes: Option<String>,
    },
    CreatePartUsage {
        file: String,
        owner_def: String,
        name: String,
        type_def: String,
    },
    CreatePort {
        file: String,
        owner_def: String,
        name: String,
        port_def: String,
        conjugated: bool,
    },
    CreateConnection {
        file: String,
        owner_def: String,
        source: String,
        target: String,
    },
    CreateInterface {
        file: String,
        owner_def: String,
        name: String,
        interface_def: String,
        source: String,
        target: String,
    },
    CreateAction {
        file: String,
        container: String,
        name: String,
        is_def: bool,
    },
    CreateControlNode {
        file: String,
        owner_action: String,
        kind: String,
        name: String,
    },
    CreateSuccession {
        file: String,
        owner_action: String,
        source: String,
        target: String,
        guard: Option<String>,
    },
    CreateRequirement {
        file: String,
        package: String,
        short_id: Option<String>,
        name: String,
        doc: String,
        is_usage: bool,
    },
    LinkSatisfy {
        file: String,
        package: String,
        requirement: String,
        by_target: String,
    },
    RenameElement {
        file: String,
        old_name: String,
        new_name: String,
    },
    UpdateElementDoc {
        file: String,
        element_name: String,
        new_doc: String,
    },
    UpdateElementShortId {
        file: String,
        element_name: String,
        new_short_id: String,
    },
    UpdateSuccessionGuard {
        file: String,
        source: String,
        target: String,
        new_guard: String,
    },
    UpdatePartUsageType {
        file: String,
        part_name: String,
        new_type: String,
        multiplicity: Option<u32>,
    },
    DeleteElement {
        file: String,
        kind_hint: Option<String>,
        name: String,
    },
    CreateSysmlElement {
        file: String,
        container: String,
        keyword: String,
        name: String,
        is_def: bool,
        specializes: Option<String>,
        type_ref: Option<String>,
        doc: Option<String>,
    },
    CreateStateTransition {
        file: String,
        owner_state: String,
        source: String,
        target: String,
        trigger: Option<String>,
        guard: Option<String>,
        effect: Option<String>,
    },
    CreateRelationship {
        file: String,
        owner_scope: String,
        kind: String,
        source: String,
        target: String,
        label: Option<String>,
        guard: Option<String>,
    },
    ToggleModifier {
        file: String,
        element_name: String,
        modifier: String,
    },
    SetVisibility {
        file: String,
        element_name: String,
        visibility: Option<String>,
    },
    SetDirection {
        file: String,
        #[serde(default)]
        owner_name: Option<String>,
        element_name: String,
        direction: Option<String>,
    },
    TogglePortConjugation {
        file: String,
        #[serde(default)]
        owner_name: Option<String>,
        port_name: String,
    },
    ToggleDefUsage {
        file: String,
        element_name: String,
    },
    ChangeElementKind {
        file: String,
        element_name: String,
        new_keyword: String,
    },
    ExtractDefinition {
        file: String,
        package: String,
        usage_name: String,
        def_name: String,
    },
    MoveElementToPackage {
        file: String,
        element_name: String,
        target_package: String,
    },
    SetFeatureValue {
        file: String,
        element_name: String,
        value_expr: String,
    },
    UpdateTransition {
        file: String,
        source: String,
        target: String,
        trigger: String,
        guard: String,
        effect: String,
    },
    CreateAttribute {
        file: String,
        owner_name: String,
        name: String,
        type_name: Option<String>,
        value_expr: Option<String>,
    },
    UpdateAttribute {
        file: String,
        owner_name: String,
        old_name: String,
        new_name: String,
        type_name: Option<String>,
        value_expr: Option<String>,
    },
    DeleteAttribute {
        file: String,
        owner_name: String,
        attr_name: String,
    },
    UpdatePartDefSpecializes {
        file: String,
        def_name: String,
        specializes: String,
    },
    DeleteSpan {
        file: String,
        start: usize,
        end: usize,
        label: String,
    },
    AddPackageImport {
        file: String,
        package_name: String,
        target: String,
        is_private: bool,
    },
}

impl SyssurCommand {
    pub fn summary(&self) -> String {
        match self {
            Self::CreatePackage { name, .. } => format!("package {name}"),
            Self::CreateView { name, view_kind, .. } => format!("view {name} : {view_kind}"),
            Self::ExposeInView { view_name, target_pattern, .. } => {
                format!("{view_name}: expose {target_pattern}")
            }
            Self::RemoveExposeInView { view_name, target_pattern, .. } => {
                format!("{view_name}: unexpose {target_pattern}")
            }
            Self::AddViewFilter { view_name, filter_expr, .. } => {
                format!("{view_name}: filter {filter_expr}")
            }
            Self::RemoveViewFilter { view_name, filter_expr, .. } => {
                format!("{view_name}: remove filter {filter_expr}")
            }
            Self::SetViewRendering { view_name, rendering, .. } => match rendering {
                Some(r) => format!("{view_name}: render {r}"),
                None => format!("{view_name}: clear render"),
            },
            Self::SetViewLayout { view_name, layout_data, .. } => match layout_data {
                Some(_) => format!("{view_name}: save layout"),
                None => format!("{view_name}: clear layout"),
            },
            Self::AddViewSatisfyViewpoint { view_name, viewpoint, .. } => {
                format!("{view_name}: satisfy {viewpoint}")
            }
            Self::RemoveViewSatisfyViewpoint { view_name, viewpoint, .. } => {
                format!("{view_name}: remove satisfy {viewpoint}")
            }
            Self::SetViewType { view_name, is_def, base_view, .. } => {
                let op = if *is_def { ":>" } else { ":" };
                match base_view {
                    Some(b) if !b.trim().is_empty() => format!("{view_name} {op} {b}"),
                    _ => format!("{view_name}: clear base view"),
                }
            }
            Self::CreatePartDef { name, .. } => format!("part def {name}"),
            Self::CreatePartUsage { owner_def, name, type_def, .. } => {
                format!("{owner_def}: part {name} : {type_def}")
            }
            Self::CreatePort { owner_def, name, port_def, conjugated, .. } => {
                let tilde = if *conjugated { "~" } else { "" };
                format!("{owner_def}: port {name} : {tilde}{port_def}")
            }
            Self::CreateConnection { source, target, .. } => format!("connect {source} to {target}"),
            Self::CreateInterface { name, interface_def, .. } => {
                format!("interface {name} : {interface_def}")
            }
            Self::CreateAction { container, name, is_def, .. } => {
                let kw = if *is_def { "action def" } else { "action" };
                format!("{container}: {kw} {name}")
            }
            Self::CreateControlNode { owner_action, kind, name, .. } => {
                format!("{owner_action}: {kind} {name}")
            }
            Self::CreateSuccession { source, target, guard, .. } => match guard {
                Some(g) => format!("first {source} if {g} then {target}"),
                None => format!("first {source} then {target}"),
            },
            Self::CreateRequirement { name, is_usage, .. } => {
                let kw = if *is_usage { "requirement" } else { "requirement def" };
                format!("{kw} {name}")
            }
            Self::LinkSatisfy { requirement, by_target, .. } => {
                format!("satisfy {requirement} by {by_target}")
            }
            Self::RenameElement { old_name, new_name, .. } => {
                format!("rename {old_name} -> {new_name}")
            }
            Self::UpdateElementDoc { element_name, .. } => {
                format!("update doc on {element_name}")
            }
            Self::UpdateElementShortId { element_name, new_short_id, .. } => {
                format!("set id <'{new_short_id}'> on {element_name}")
            }
            Self::UpdateSuccessionGuard { source, target, new_guard, .. } => {
                if new_guard.trim().is_empty() {
                    format!("clear guard {source} -> {target}")
                } else {
                    format!("guard {source} -> {target}: {new_guard}")
                }
            }
            Self::UpdatePartUsageType { part_name, new_type, .. } => {
                format!("set {part_name} : {new_type}")
            }
            Self::DeleteElement { name, .. } => format!("delete {name}"),
            Self::CreateSysmlElement { keyword, is_def, name, .. } => {
                let d = if *is_def { " def" } else { "" };
                format!("{keyword}{d} {name}")
            }
            Self::CreateStateTransition { source, target, .. } => {
                format!("transition {source} -> {target}")
            }
            Self::CreateRelationship { kind, source, target, .. } => {
                format!("{kind} {source} -> {target}")
            }
            Self::ToggleModifier { element_name, modifier, .. } => {
                format!("toggle {modifier} on {element_name}")
            }
            Self::SetVisibility { element_name, visibility, .. } => {
                format!("visibility {:?} on {element_name}", visibility)
            }
            Self::SetDirection { element_name, direction, .. } => {
                format!("direction {:?} on {element_name}", direction)
            }
            Self::TogglePortConjugation { port_name, .. } => {
                format!("toggle ~ on {port_name}")
            }
            Self::ToggleDefUsage { element_name, .. } => {
                format!("toggle def/usage on {element_name}")
            }
            Self::ChangeElementKind { element_name, new_keyword, .. } => {
                format!("convert {element_name} to {new_keyword}")
            }
            Self::ExtractDefinition { usage_name, def_name, .. } => {
                format!("extract def {def_name} from {usage_name}")
            }
            Self::MoveElementToPackage { element_name, target_package, .. } => {
                format!("move {element_name} -> {target_package}")
            }
            Self::SetFeatureValue { element_name, value_expr, .. } => {
                format!("set {element_name} = {value_expr}")
            }
            Self::UpdateTransition { source, target, .. } => {
                format!("update transition {source} -> {target}")
            }
            Self::CreateAttribute { owner_name, name, .. } => {
                format!("{owner_name}: attribute {name}")
            }
            Self::UpdateAttribute { owner_name, old_name, new_name, .. } => {
                if old_name == new_name {
                    format!("{owner_name}: update attribute {new_name}")
                } else {
                    format!("{owner_name}: attribute {old_name} -> {new_name}")
                }
            }
            Self::DeleteAttribute { owner_name, attr_name, .. } => {
                format!("{owner_name}: delete attribute {attr_name}")
            }
            Self::UpdatePartDefSpecializes { def_name, specializes, .. } => {
                if specializes.trim().is_empty() {
                    format!("clear specialization on {def_name}")
                } else {
                    format!("{def_name} :> {specializes}")
                }
            }
            Self::DeleteSpan { label, .. } => format!("delete {label}"),
            Self::AddPackageImport { package_name, target, .. } => {
                format!("{package_name}: import {target}")
            }
        }
    }

    pub fn target_file(&self) -> &str {
        match self {
            Self::CreatePackage { file, .. }
            | Self::AddPackageImport { file, .. }
            | Self::CreateView { file, .. }
            | Self::ExposeInView { file, .. }
            | Self::RemoveExposeInView { file, .. }
            | Self::AddViewFilter { file, .. }
            | Self::RemoveViewFilter { file, .. }
            | Self::SetViewRendering { file, .. }
            | Self::SetViewLayout { file, .. }
            | Self::AddViewSatisfyViewpoint { file, .. }
            | Self::RemoveViewSatisfyViewpoint { file, .. }
            | Self::SetViewType { file, .. }
            | Self::CreatePartDef { file, .. }
            | Self::CreatePartUsage { file, .. }
            | Self::CreatePort { file, .. }
            | Self::CreateConnection { file, .. }
            | Self::CreateInterface { file, .. }
            | Self::CreateAction { file, .. }
            | Self::CreateControlNode { file, .. }
            | Self::CreateSuccession { file, .. }
            | Self::CreateRequirement { file, .. }
            | Self::LinkSatisfy { file, .. }
            | Self::RenameElement { file, .. }
            | Self::UpdateElementDoc { file, .. }
            | Self::UpdateElementShortId { file, .. }
            | Self::UpdateSuccessionGuard { file, .. }
            | Self::UpdatePartUsageType { file, .. }
            | Self::DeleteElement { file, .. }
            | Self::CreateSysmlElement { file, .. }
            | Self::CreateStateTransition { file, .. }
            | Self::CreateRelationship { file, .. }
            | Self::ToggleModifier { file, .. }
            | Self::SetVisibility { file, .. }
            | Self::SetDirection { file, .. }
            | Self::TogglePortConjugation { file, .. }
            | Self::ToggleDefUsage { file, .. }
            | Self::ChangeElementKind { file, .. }
            | Self::ExtractDefinition { file, .. }
            | Self::MoveElementToPackage { file, .. }
            | Self::SetFeatureValue { file, .. }
            | Self::UpdateTransition { file, .. }
            | Self::CreateAttribute { file, .. }
            | Self::UpdateAttribute { file, .. }
            | Self::DeleteAttribute { file, .. }
            | Self::UpdatePartDefSpecializes { file, .. }
            | Self::DeleteSpan { file, .. } => file,
        }
    }
}

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("target file '{0}' not found")]
    MissingFile(String),
    #[error("container '{0}' not found in '{1}'")]
    MissingContainer(String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub summary: String,
    pub file: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, Default)]
pub struct CommandHistory {
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
}

impl CommandHistory {
    pub fn entries(&self) -> &[HistoryEntry] {
        &self.undo_stack
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn record(&mut self, entry: HistoryEntry) {
        self.undo_stack.push(entry);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> Option<HistoryEntry> {
        let entry = self.undo_stack.pop()?;
        self.redo_stack.push(entry.clone());
        Some(entry)
    }

    pub fn redo(&mut self) -> Option<HistoryEntry> {
        let entry = self.redo_stack.pop()?;
        self.undo_stack.push(entry.clone());
        Some(entry)
    }
}

/// Compiles a `SyssurCommand` into a span-anchored `TextEdit` against the current `.sysml` text.
pub fn plan_text_edit(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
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
                    "{prefix}\npackage {fname} {{\n    import StandardViewDefinitions::*;\n}}\n"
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
            plan_insert_into_container(
                &file,
                current_text,
                &["view def", "view"],
                view_name,
                &stmt,
            )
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
        } => set_view_type_edit(&file, current_text, view_name, *is_def, base_view.as_deref()),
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
            plan_insert_into_container(&file, current_text, &["package", "part def", "part"], package, &stmt)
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
            plan_insert_into_container(
                &file,
                current_text,
                &["part def", "part"],
                owner_def,
                &stmt,
            )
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
            let src = if source == "start" {
                "start".to_string()
            } else {
                format_sysml_name(source)
            };
            let dst = if target == "done" {
                "done".to_string()
            } else {
                format_sysml_name(target)
            };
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
            container,
            keyword,
            name,
            *is_def,
            specializes.as_deref(),
            type_ref.as_deref(),
            doc.as_deref(),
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
            let src = if source == "start" {
                "start".to_string()
            } else {
                format_sysml_name(source)
            };
            let dst = if target == "done" {
                "done".to_string()
            } else {
                format_sysml_name(target)
            };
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
            owner_scope,
            kind,
            source,
            target,
            label.as_deref(),
            guard.as_deref(),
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
        SyssurCommand::CreateAttribute {
            owner_name,
            name,
            type_name,
            value_expr,
            ..
        } => {
            let stmt = format_attribute_stmt("        ", false, name, type_name.as_deref(), value_expr.as_deref());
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
    }
}

fn add_package_import_edit(
    file: &str,
    text: &str,
    package_name: &str,
    target: &str,
    is_private: bool,
) -> Result<TextEdit, CommandError> {
    let vis = if is_private { "private " } else { "" };
    let clean_target = format_sysml_path(target.trim_end_matches("::*").trim_end_matches("::**"));
    let suffix = if target.ends_with("::**") {
        "::**"
    } else if target.ends_with("::*") || !target.contains("::") {
        "::*"
    } else {
        ""
    };
    let stmt_trim = format!("{vis}import {clean_target}{suffix};");
    if text.contains(&format!("import {clean_target}{suffix};")) {
        return Ok(TextEdit {
            file: file.to_string(),
            start: 0,
            end: 0,
            replacement: String::new(),
        });
    }

    if let Some(header_idx) = find_header_index(
        text,
        &["standard library package", "library package", "package"],
        package_name,
    ) {
        if let Some(brace_rel) = text[header_idx..].find('{') {
            let after_brace = header_idx + brace_rel + 1;
            let insert_at = if text[after_brace..].starts_with('\n') {
                after_brace + 1
            } else {
                after_brace
            };
            let prefix = if insert_at == after_brace { "\n" } else { "" };
            return Ok(TextEdit {
                file: file.to_string(),
                start: insert_at,
                end: insert_at,
                replacement: format!("{prefix}    {stmt_trim}\n"),
            });
        }
    }

    plan_insert_into_container(
        file,
        text,
        &["standard library package", "library package", "package"],
        package_name,
        &format!("    {stmt_trim}\n"),
    )
}

fn format_attribute_stmt(
    indent: &str,
    redefines: bool,
    name: &str,
    type_name: Option<&str>,
    value_expr: Option<&str>,
) -> String {
    let fname = format_sysml_name(name);
    let mut stmt = if redefines {
        format!("{indent}attribute redefines {fname}")
    } else {
        format!("{indent}attribute {fname}")
    };
    if let Some(ty) = type_name.map(str::trim).filter(|t| !t.is_empty()) {
        if ty.starts_with(":>") || ty.starts_with(":>>") {
            stmt.push(' ');
            stmt.push_str(ty);
        } else {
            stmt.push_str(" : ");
            stmt.push_str(ty);
        }
    }
    if let Some(val) = value_expr.map(str::trim).filter(|v| !v.is_empty()) {
        stmt.push_str(" = ");
        stmt.push_str(val);
    }
    stmt.push_str(";\n");
    stmt
}

fn find_container_inner_span(
    text: &str,
    kind_prefixes: &[&str],
    owner_name: &str,
) -> Option<(usize, usize)> {
    let header_idx = find_header_index(text, kind_prefixes, owner_name)?;
    let rest = &text[header_idx..];
    let brace_rel = rest.find('{')?;
    if let Some(semi_rel) = rest.find(';') {
        if semi_rel < brace_rel {
            return None;
        }
    }
    let open_abs = header_idx + brace_rel;
    let mut depth = 0usize;
    for (rel, ch) in text[open_abs..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open_abs + 1, open_abs + rel));
                }
            }
            _ => {}
        }
    }
    None
}

/// Finds a direct-child `attribute ...;` line matching `attr_name` at brace depth 0 inside `owner_name`.
fn find_attr_line_in_owner(
    text: &str,
    owner_name: &str,
    attr_name: &str,
) -> Option<(usize, usize, String, bool)> {
    let (inner_start, inner_end) =
        find_container_inner_span(text, &["part def", "part", "item def", "item"], owner_name)?;
    let short = attr_name.trim().trim_matches('\'');
    let mut depth = 0usize;
    let mut pos = inner_start;
    for line in text[inner_start..inner_end].split_inclusive('\n') {
        let line_start = pos;
        let line_end = pos + line.len();
        pos = line_end;
        let trimmed = line.trim();
        let at_top = depth == 0;
        depth += line.matches('{').count();
        depth = depth.saturating_sub(line.matches('}').count());
        if !at_top {
            continue;
        }
        let body = trimmed.split("//").next().unwrap_or("").trim();
        if !body.contains("attribute ") && !body.starts_with("attribute\t") {
            continue;
        }
        if !body.ends_with(';') || body.contains('{') {
            continue;
        }
        let matches_name = body.contains(&format!("'{short}'"))
            || body.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|tok| tok == short);
        if matches_name {
            let indent: String = line
                .chars()
                .take_while(|c| *c == ' ' || *c == '\t')
                .collect();
            let is_redef = body.contains("redefines ") || body.contains(":>>");
            return Some((line_start, line_end, indent, is_redef));
        }
    }
    None
}

fn update_attribute_edit(
    file: &str,
    text: &str,
    owner_name: &str,
    old_name: &str,
    new_name: &str,
    type_name: Option<&str>,
    value_expr: Option<&str>,
) -> Result<TextEdit, CommandError> {
    if let Some((start, end, indent, is_redef)) = find_attr_line_in_owner(text, owner_name, old_name)
    {
        let mut replacement = format_attribute_stmt(&indent, is_redef, new_name, type_name, value_expr);
        if !text[start..end].ends_with('\n') && replacement.ends_with('\n') {
            replacement.pop();
        }
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement,
        });
    }
    // Overriding an inherited attribute locally on a PartDef/PartUsage: insert `attribute redefines`.
    let stmt = format_attribute_stmt("        ", true, new_name, type_name, value_expr);
    plan_insert_into_container(
        file,
        text,
        &["part def", "part", "item def", "item"],
        owner_name,
        &stmt,
    )
}

fn delete_attribute_edit(
    file: &str,
    text: &str,
    owner_name: &str,
    attr_name: &str,
) -> Result<TextEdit, CommandError> {
    if let Some((start, end, _, _)) = find_attr_line_in_owner(text, owner_name, attr_name) {
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement: String::new(),
        });
    }
    Err(CommandError::MissingContainer(
        format!("{owner_name}::{attr_name}"),
        file.to_string(),
    ))
}

fn update_part_def_specializes_edit(
    file: &str,
    text: &str,
    def_name: &str,
    specializes: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["part def"], def_name)
        .ok_or_else(|| CommandError::MissingContainer(def_name.to_string(), file.to_string()))?;
    let rest = &text[header_idx..];
    let term_rel = rest
        .find('{')
        .into_iter()
        .chain(rest.find(';'))
        .min()
        .ok_or_else(|| CommandError::MissingContainer(def_name.to_string(), file.to_string()))?;
    let term_abs = header_idx + term_rel;
    let term_ch = text.as_bytes()[term_abs] as char;
    let header_slice = &text[header_idx..term_abs];

    let spec_pos = header_slice
        .find(":>")
        .or_else(|| header_slice.find(" specializes "));
    let clean_spec = specializes.trim();
    let replacement = match spec_pos {
        Some(rel) => {
            let prefix = header_slice[..rel].trim_end();
            if clean_spec.is_empty() {
                if term_ch == '{' {
                    format!("{prefix} ")
                } else {
                    prefix.to_string()
                }
            } else if term_ch == '{' {
                format!("{prefix} :> {clean_spec} ")
            } else {
                format!("{prefix} :> {clean_spec}")
            }
        }
        None => {
            let prefix = header_slice.trim_end();
            if clean_spec.is_empty() {
                header_slice.to_string()
            } else if term_ch == '{' {
                format!("{prefix} :> {clean_spec} ")
            } else {
                format!("{prefix} :> {clean_spec}")
            }
        }
    };

    Ok(TextEdit {
        file: file.to_string(),
        start: header_idx,
        end: term_abs,
        replacement,
    })
}

pub fn apply_text_edit(text: &str, edit: &TextEdit) -> String {
    let mut out = String::with_capacity(text.len() + edit.replacement.len());
    out.push_str(&text[..edit.start]);
    out.push_str(&edit.replacement);
    out.push_str(&text[edit.end..]);
    out
}

const ALL_CONTAINER_PREFIXES: &[&str] = &[
    "standard library package",
    "library package",
    "package",
    "part def",
    "part",
    "port def",
    "port",
    "action def",
    "action",
    "state def",
    "state",
    "requirement def",
    "requirement",
    "constraint def",
    "constraint",
    "concern def",
    "concern",
    "calc def",
    "calc",
    "use case def",
    "use case",
    "analysis def",
    "analysis",
    "verification def",
    "verification",
    "case def",
    "case",
    "item def",
    "item",
    "attribute def",
    "attribute",
    "enum def",
    "enum",
    "occurrence def",
    "occurrence",
    "connection def",
    "connection",
    "interface def",
    "interface",
    "allocation def",
    "allocation",
    "flow def",
    "flow",
    "view def",
    "view",
    "viewpoint def",
    "viewpoint",
    "rendering def",
    "rendering",
    "metadata def",
    "metadata",
    "fork",
    "join",
    "decide",
    "merge",
    "comment",
    "alias",
];

fn find_header_index(text: &str, kind_prefixes: &[&str], name: &str) -> Option<usize> {
    let formatted = format_sysml_name(name);
    let quoted = format!("'{}'", name.trim().trim_matches('\''));
    for prefix in kind_prefixes {
        for cand in [formatted.as_str(), quoted.as_str(), name.trim()] {
            let pat = format!("{prefix} {cand}");
            if let Some(idx) = find_whole_header(text, &pat) {
                return Some(idx);
            }
        }
    }
    // Also support declarations with `<'ID'>` or modifiers before the name
    let short_target = name.trim().trim_matches('\'');
    for prefix in kind_prefixes {
        let mut search_from = 0;
        while let Some(rel) = text[search_from..].find(prefix) {
            let abs = search_from + rel;
            let prev_ok = text[..abs]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace());
            let after_kw = abs + prefix.len();
            let kw_end_ok = text[after_kw..]
                .chars()
                .next()
                .is_some_and(|c| c.is_whitespace());
            if prev_ok && kw_end_ok {
                let line_end = text[abs..].find('\n').map(|n| abs + n).unwrap_or(text.len());
                let header_slice = &text[abs..line_end];
                if header_slice.contains(&format!("'{short_target}'"))
                    || header_slice
                        .split_whitespace()
                        .any(|tok| tok.trim_end_matches(['{', ';', ':', '[']) == short_target)
                {
                    return Some(abs);
                }
            }
            search_from = abs + prefix.len();
        }
    }
    None
}

fn find_whole_header(text: &str, pat: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(rel) = text[from..].find(pat) {
        let idx = from + rel;
        let prev_ok = text[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace());
        let after = idx + pat.len();
        let next_ok = text[after..]
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '{' | ';' | ':' | '['));
        if prev_ok && next_ok {
            return Some(idx);
        }
        from = idx + pat.len();
    }
    None
}

fn plan_insert_into_container(
    file: &str,
    text: &str,
    kind_prefixes: &[&str],
    container_name: &str,
    stmt: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, kind_prefixes, container_name)
        .ok_or_else(|| CommandError::MissingContainer(container_name.to_string(), file.to_string()))?;

    let rest = &text[header_idx..];
    let brace_rel = rest.find('{');
    let semi_rel = rest.find(';');

    // If semicolon comes before '{' (or there is no '{'), expand `...;` into `... {\n<stmt><indent>}`
    let is_semicolon_leaf = match (semi_rel, brace_rel) {
        (Some(s), Some(b)) => s < b,
        (Some(_), None) => true,
        _ => false,
    };

    if is_semicolon_leaf {
        let semi_abs = header_idx + semi_rel.unwrap();
        let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = text[line_start..header_idx]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        return Ok(TextEdit {
            file: file.to_string(),
            start: semi_abs,
            end: semi_abs + 1,
            replacement: format!(" {{\n{stmt}{indent}}}"),
        });
    }

    let open_rel = brace_rel
        .ok_or_else(|| CommandError::MissingContainer(container_name.to_string(), file.to_string()))?;
    let mut depth = 0usize;
    for (rel, ch) in text[header_idx + open_rel..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    let abs = header_idx + open_rel + rel;
                    let line_start = text[..abs].rfind('\n').map(|i| i + 1).unwrap_or(abs);
                    let insert_at = if text[line_start..abs]
                        .chars()
                        .all(|c| c == ' ' || c == '\t')
                    {
                        line_start
                    } else {
                        abs
                    };
                    return Ok(TextEdit {
                        file: file.to_string(),
                        start: insert_at,
                        end: insert_at,
                        replacement: stmt.to_string(),
                    });
                }
            }
            _ => {}
        }
    }

    Err(CommandError::MissingContainer(
        container_name.to_string(),
        file.to_string(),
    ))
}

fn find_view_body_range(text: &str, view_name: &str) -> Result<Option<(usize, usize)>, CommandError> {
    let file_err = || CommandError::MissingContainer(view_name.to_string(), String::new());
    let header_idx = find_header_index(text, &["view def", "view"], view_name).ok_or_else(file_err)?;
    let rest = &text[header_idx..];
    let brace_rel = rest.find('{');
    let semi_rel = rest.find(';');
    match (brace_rel, semi_rel) {
        (Some(b), Some(s)) if s < b => return Ok(None),
        (None, _) => return Ok(None),
        _ => {}
    }
    let open_abs = header_idx + brace_rel.unwrap();
    let mut depth = 0usize;
    for (rel, ch) in text[open_abs..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some((open_abs + 1, open_abs + rel)));
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

/// Returns `(line_start, line_end_excl_newline, next_line_start)` for the first top-level
/// statement inside `view_name`'s body matching `predicate(trimmed_line)`.
fn find_top_level_line_in_view_body(
    file: &str,
    text: &str,
    view_name: &str,
    predicate: impl Fn(&str) -> bool,
) -> Result<Option<(usize, usize, usize)>, CommandError> {
    let body = find_view_body_range(text, view_name).map_err(|_| {
        CommandError::MissingContainer(view_name.to_string(), file.to_string())
    })?;
    let Some((body_start, body_end)) = body else {
        return Ok(None);
    };
    let body_slice = &text[body_start..body_end];
    let mut depth = 0i32;
    let mut rel_pos = 0usize;
    for segment in body_slice.split_inclusive('\n') {
        let seg_start = body_start + rel_pos;
        let line_no_nl = segment.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line_no_nl.trim();
        let depth_before = depth;
        for ch in line_no_nl.chars() {
            match ch {
                '{' => depth += 1,
                '}' => depth -= 1,
                _ => {}
            }
        }
        if depth_before == 0 && !trimmed.is_empty() && predicate(trimmed) {
            let line_start = text[..seg_start].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let line_end = seg_start + line_no_nl.len();
            let next_start = seg_start + segment.len();
            return Ok(Some((line_start, line_end, next_start)));
        }
        rel_pos += segment.len();
    }
    Ok(None)
}

fn remove_matching_line_in_view_body(
    file: &str,
    text: &str,
    view_name: &str,
    predicate: impl Fn(&str) -> bool,
) -> Result<TextEdit, CommandError> {
    if let Some((line_start, line_end, next_start)) =
        find_top_level_line_in_view_body(file, text, view_name, predicate)?
    {
        let (start, end) = if next_start > line_end {
            (line_start, next_start)
        } else {
            let s = if line_start > 0 { line_start - 1 } else { 0 };
            (s, line_end)
        };
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement: String::new(),
        });
    }
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: 0,
        replacement: String::new(),
    })
}

fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn remove_expose_in_view_edit(
    file: &str,
    text: &str,
    view_name: &str,
    target_pattern: &str,
) -> Result<TextEdit, CommandError> {
    let target_norm = strip_ws(
        target_pattern
            .trim()
            .trim_start_matches("expose ")
            .trim_end_matches(';'),
    );
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed.strip_prefix("expose ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return strip_ws(inner) == target_norm;
            }
        }
        false
    })
}

fn add_view_filter_edit(
    file: &str,
    text: &str,
    view_name: &str,
    filter_expr: &str,
) -> Result<TextEdit, CommandError> {
    let clean = filter_expr
        .trim()
        .trim_start_matches("filter ")
        .trim_end_matches(';')
        .trim();
    if clean.is_empty() {
        return Ok(TextEdit {
            file: file.to_string(),
            start: 0,
            end: 0,
            replacement: String::new(),
        });
    }
    let stmt = format!("        filter {clean};\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

fn remove_view_filter_edit(
    file: &str,
    text: &str,
    view_name: &str,
    filter_expr: &str,
) -> Result<TextEdit, CommandError> {
    let target_norm = strip_ws(
        filter_expr
            .trim()
            .trim_start_matches("filter ")
            .trim_end_matches(';'),
    );
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed.strip_prefix("filter ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return strip_ws(inner) == target_norm;
            }
        }
        false
    })
}

fn set_view_rendering_edit(
    file: &str,
    text: &str,
    view_name: &str,
    rendering: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let clean = rendering
        .map(|r| {
            r.trim()
                .trim_start_matches("render ")
                .trim_end_matches(';')
                .trim()
        })
        .unwrap_or("");
    if clean.is_empty() {
        return remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
            trimmed.starts_with("render ") && trimmed.ends_with(';')
        });
    }
    let formatted_target = format_sysml_path(clean);
    if let Some((line_start, line_end, _)) =
        find_top_level_line_in_view_body(file, text, view_name, |trimmed| {
            trimmed.starts_with("render ") && trimmed.ends_with(';')
        })?
    {
        let indent: String = text[line_start..line_end]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        return Ok(TextEdit {
            file: file.to_string(),
            start: line_start,
            end: line_end,
            replacement: format!("{indent}render {formatted_target};"),
        });
    }
    let stmt = format!("        render {formatted_target};\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

fn escape_sysml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out
}

fn is_diagram_layout_line(trimmed: &str) -> bool {
    trimmed.starts_with("@DiagramLayout") || trimmed.starts_with("metadata DiagramLayout")
}

fn set_view_layout_edit(
    file: &str,
    text: &str,
    view_name: &str,
    layout_data: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let clean = layout_data.map(str::trim).unwrap_or("");
    if clean.is_empty() {
        return remove_matching_line_in_view_body(file, text, view_name, is_diagram_layout_line);
    }
    let escaped = escape_sysml_string(clean);
    let stmt_inline = format!("@DiagramLayout {{ data = \"{escaped}\"; }}");
    if let Some((line_start, line_end, _)) =
        find_top_level_line_in_view_body(file, text, view_name, is_diagram_layout_line)?
    {
        let indent: String = text[line_start..line_end]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        return Ok(TextEdit {
            file: file.to_string(),
            start: line_start,
            end: line_end,
            replacement: format!("{indent}{stmt_inline}"),
        });
    }
    let stmt = format!("        {stmt_inline}\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

fn add_view_satisfy_viewpoint_edit(
    file: &str,
    text: &str,
    view_name: &str,
    viewpoint: &str,
) -> Result<TextEdit, CommandError> {
    let clean = viewpoint
        .trim()
        .trim_start_matches("satisfy ")
        .trim_end_matches(';')
        .trim();
    if clean.is_empty() {
        return Ok(TextEdit {
            file: file.to_string(),
            start: 0,
            end: 0,
            replacement: String::new(),
        });
    }
    let stmt = format!("        satisfy {};\n", format_sysml_path(clean));
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

fn remove_view_satisfy_viewpoint_edit(
    file: &str,
    text: &str,
    view_name: &str,
    viewpoint: &str,
) -> Result<TextEdit, CommandError> {
    let clean = viewpoint
        .trim()
        .trim_start_matches("satisfy ")
        .trim_end_matches(';')
        .trim();
    let short = clean.rsplit("::").next().unwrap_or(clean).trim_matches('\'');
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed.strip_prefix("satisfy ").or_else(|| trimmed.strip_prefix("assert satisfy ")) {
            if let Some(inner) = rest.strip_suffix(';') {
                let target_tok = inner.split(" by ").next().unwrap_or(inner).trim();
                let tok_short = target_tok.rsplit("::").next().unwrap_or(target_tok).trim_matches('\'');
                return target_tok == clean || tok_short == short;
            }
        } else if let Some(rest) = trimmed.strip_prefix("viewpoint ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return inner.trim() == clean
                    || inner.split(':').next().unwrap_or(inner).trim().trim_matches('\'') == short;
            }
        }
        false
    })
}

fn find_spec_or_typing_pos(header: &str) -> Option<usize> {
    let bytes = header.as_bytes();
    let mut in_single = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '\'' {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if !in_single {
            if header[i..].starts_with(":>")
                || (ch == ':' && !header[i..].starts_with("::"))
                || header[i..].starts_with(" specializes ")
            {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn set_view_type_edit(
    file: &str,
    text: &str,
    view_name: &str,
    is_def: bool,
    base_view: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["view def", "view"], view_name)
        .ok_or_else(|| CommandError::MissingContainer(view_name.to_string(), file.to_string()))?;
    let rest = &text[header_idx..];
    let term_rel = rest
        .find('{')
        .into_iter()
        .chain(rest.find(';'))
        .min()
        .ok_or_else(|| CommandError::MissingContainer(view_name.to_string(), file.to_string()))?;
    let term_abs = header_idx + term_rel;
    let term_ch = text.as_bytes()[term_abs] as char;
    let header_slice = &text[header_idx..term_abs];
    let prefix = match find_spec_or_typing_pos(header_slice) {
        Some(rel) => header_slice[..rel].trim_end(),
        None => header_slice.trim_end(),
    };
    let clean_base = base_view.map(str::trim).unwrap_or("");
    let op = if is_def { ":>" } else { ":" };
    let replacement = if clean_base.is_empty() {
        if term_ch == '{' {
            format!("{prefix} ")
        } else {
            prefix.to_string()
        }
    } else {
        let formatted_base = format_sysml_path(clean_base);
        if term_ch == '{' {
            format!("{prefix} {op} {formatted_base} ")
        } else {
            format!("{prefix} {op} {formatted_base}")
        }
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: header_idx,
        end: term_abs,
        replacement,
    })
}

fn find_element_block_span(
    text: &str,
    kind_hint: Option<&str>,
    name: &str,
) -> Option<(usize, usize)> {
    let header_idx = if let Some(hint) = kind_hint {
        find_header_index(text, &[hint], name)
            .or_else(|| find_header_index(text, ALL_CONTAINER_PREFIXES, name))?
    } else {
        find_header_index(text, ALL_CONTAINER_PREFIXES, name)?
    };
    let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let rest = &text[header_idx..];
    let brace_rel = rest.find('{');
    let semi_rel = rest.find(';');

    let is_semi = match (semi_rel, brace_rel) {
        (Some(s), Some(b)) => s < b,
        (Some(_), None) => true,
        _ => false,
    };

    let mut end = if is_semi {
        header_idx + semi_rel? + 1
    } else if let Some(open_rel) = brace_rel {
        let mut depth = 0usize;
        let mut close_abs = None;
        for (rel, ch) in text[header_idx + open_rel..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close_abs = Some(header_idx + open_rel + rel + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        close_abs?
    } else {
        text[header_idx..]
            .find('\n')
            .map(|n| header_idx + n)
            .unwrap_or(text.len())
    };

    if text[end..].starts_with("\r\n") {
        end += 2;
    } else if text[end..].starts_with('\n') {
        end += 1;
    }
    Some((line_start, end))
}

fn delete_element_edit(
    file: &str,
    text: &str,
    kind_hint: Option<&str>,
    name: &str,
) -> Result<TextEdit, CommandError> {
    let (start, end) = find_element_block_span(text, kind_hint, name)
        .ok_or_else(|| CommandError::MissingContainer(name.to_string(), file.to_string()))?;
    Ok(TextEdit {
        file: file.to_string(),
        start,
        end,
        replacement: String::new(),
    })
}

fn delete_span_edit(
    file: &str,
    text: &str,
    start: usize,
    end: usize,
) -> Result<TextEdit, CommandError> {
    if start >= end
        || end > text.len()
        || !text.is_char_boundary(start)
        || !text.is_char_boundary(end)
    {
        return Err(CommandError::MissingContainer(
            format!("span {start}..{end}"),
            file.to_string(),
        ));
    }

    let line_start = text[..start].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let leading_only_ws = text[line_start..start]
        .bytes()
        .all(|b| b == b' ' || b == b'\t');
    let del_start = if leading_only_ws { line_start } else { start };

    let mut del_end = end;
    while del_end < text.len() && matches!(text.as_bytes()[del_end], b' ' | b'\t') {
        del_end += 1;
    }
    if leading_only_ws {
        if text[del_end..].starts_with("\r\n") {
            del_end += 2;
        } else if text[del_end..].starts_with('\n') {
            del_end += 1;
        }
    }

    Ok(TextEdit {
        file: file.to_string(),
        start: del_start,
        end: del_end,
        replacement: String::new(),
    })
}

#[allow(clippy::too_many_arguments)]
fn create_sysml_element_edit(
    file: &str,
    text: &str,
    container: &str,
    keyword: &str,
    name: &str,
    is_def: bool,
    specializes: Option<&str>,
    type_ref: Option<&str>,
    doc: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let fname = format_sysml_name(name);
    let kw = keyword.trim();

    if kw == "package" || kw == "library package" {
        let insert_at = text.len();
        let prefix = if text.ends_with('\n') || text.is_empty() {
            ""
        } else {
            "\n"
        };
        return Ok(TextEdit {
            file: file.to_string(),
            start: insert_at,
            end: insert_at,
            replacement: format!(
                "{prefix}\n{kw} {fname} {{\n    import StandardViewDefinitions::*;\n}}\n"
            ),
        });
    }

    let stmt = match kw {
        "comment" => {
            let body = doc.unwrap_or("Comment text");
            format!("    comment {fname} /* {body} */\n")
        }
        "import" => format!("    import {fname}::*;\n"),
        "alias" => {
            let tgt = type_ref.unwrap_or("Target");
            format!("    alias {fname} for {tgt};\n")
        }
        "filter" => format!("    filter {name};\n"),
        "perform action" => format!("        perform action {fname};\n"),
        "exhibit state" => format!("        exhibit state {fname};\n"),
        "include use case" => format!("        include use case {fname};\n"),
        "assert constraint" => format!("        assert constraint {fname};\n"),
        "accept" => format!("        accept {fname} : Event;\n"),
        "send" => format!("        send {fname}();\n"),
        "assign" => format!("        assign {fname} := true;\n"),
        "terminate" => "        terminate;\n".to_string(),
        "if" => format!("        if true {{ action {fname}; }}\n"),
        "while" | "loop" => format!("        while true {{ action {fname}; }}\n"),
        "for" => format!("        for i in 1..2 {{ action {fname}; }}\n"),
        "subject" | "actor" | "stakeholder" => {
            let ty = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            format!("        {kw} {fname}{ty};\n")
        }
        "event" | "timeslice" | "snapshot" => {
            let prefix = if kw == "event" {
                "event occurrence"
            } else {
                kw
            };
            format!("        {prefix} {fname};\n")
        }
        "ref" => {
            let ty = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            format!("        ref {fname}{ty};\n")
        }
        "verification" => {
            let def_kw = if is_def { "verification def" } else { "verification" };
            let doc_line = doc
                .filter(|d| !d.trim().is_empty())
                .map(|d| format!("        doc /* {} */\n", d.trim()))
                .unwrap_or_default();
            format!("    {def_kw} {fname} {{\n{doc_line}        objective {{ }}\n    }}\n")
        }
        "enum" if is_def => {
            format!("    enum def {fname} {{\n        enum optionA;\n        enum optionB;\n    }}\n")
        }
        _ => {
            let def_part = if is_def { " def" } else { "" };
            let spec_part = specializes
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!(" :> {}", format_sysml_name(s)))
                .unwrap_or_default();
            let type_part = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            if let Some(d) = doc.filter(|d| !d.trim().is_empty()) {
                format!(
                    "    {kw}{def_part} {fname}{spec_part}{type_part} {{\n        doc /* {} */\n    }}\n",
                    d.trim()
                )
            } else if is_def
                || matches!(
                    kw,
                    "part" | "action" | "state" | "case" | "use case" | "analysis" | "requirement"
                )
            {
                format!("    {kw}{def_part} {fname}{spec_part}{type_part} {{\n    }}\n")
            } else {
                format!("    {kw}{def_part} {fname}{spec_part}{type_part};\n")
            }
        }
    };

    plan_insert_into_container(file, text, ALL_CONTAINER_PREFIXES, container, &stmt)
}

#[allow(clippy::too_many_arguments)]
fn create_relationship_edit(
    file: &str,
    text: &str,
    owner_scope: &str,
    kind: &str,
    source: &str,
    target: &str,
    label: Option<&str>,
    guard: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let src_fmt = if source == "start" {
        "start".to_string()
    } else {
        format_sysml_path(source)
    };
    let dst_fmt = if target == "done" {
        "done".to_string()
    } else {
        format_sysml_path(target)
    };

    match kind {
        "specialization" | "subsetting" | "redefinition" | "reference_subsetting" | "typing" => {
            let op = match kind {
                "redefinition" => ":>>",
                "reference_subsetting" => "::>",
                "typing" => ":",
                _ => ":>",
            };
            return add_specialization_clause(file, text, source, op, &dst_fmt);
        }
        _ => {}
    }

    let stmt = match kind {
        "connection" => format!("        connect {src_fmt} to {dst_fmt};\n"),
        "interface" => {
            let lname = label
                .filter(|l| !l.trim().is_empty())
                .map(format_sysml_name)
                .unwrap_or_else(|| "link".to_string());
            format!("        interface {lname} connect {src_fmt} to {dst_fmt};\n")
        }
        "binding" => format!("        bind {src_fmt} = {dst_fmt};\n"),
        "flow" => format!("        flow from {src_fmt} to {dst_fmt};\n"),
        "allocate" => format!("        allocate {src_fmt} to {dst_fmt};\n"),
        "dependency" => format!("    dependency from {src_fmt} to {dst_fmt};\n"),
        "satisfy" => format!("    satisfy {dst_fmt} by {src_fmt};\n"),
        "verify" => format!("        objective {{ verify {dst_fmt}; }}\n"),
        "transition" => {
            let grd = guard
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(|g| format!(" if {g}"))
                .unwrap_or_default();
            format!("        transition first {src_fmt}{grd} then {dst_fmt};\n")
        }
        "succession" | "guarded_succession" => {
            let grd = guard
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(|g| format!(" if {g}"))
                .unwrap_or_default();
            format!("        first {src_fmt}{grd} then {dst_fmt};\n")
        }
        _ => format!("        connect {src_fmt} to {dst_fmt};\n"),
    };

    plan_insert_into_container(file, text, ALL_CONTAINER_PREFIXES, owner_scope, &stmt)
}

fn add_specialization_clause(
    file: &str,
    text: &str,
    element_name: &str,
    op: &str,
    target: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, ALL_CONTAINER_PREFIXES, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let line_end = text[header_idx..]
        .find('\n')
        .map(|n| header_idx + n)
        .unwrap_or(text.len());
    let header_line = &text[header_idx..line_end];
    let insert_pos = header_line
        .find('{')
        .or_else(|| header_line.find(';'))
        .map(|rel| header_idx + rel)
        .unwrap_or(line_end);
    let prefix = if text[..insert_pos].ends_with(' ') {
        ""
    } else {
        " "
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: insert_pos,
        end: insert_pos,
        replacement: format!("{prefix}{op} {target} "),
    })
}

fn header_line_bounds(
    file: &str,
    text: &str,
    element_name: &str,
) -> Result<(usize, usize, usize), CommandError> {
    let header_idx = find_header_index(text, ALL_CONTAINER_PREFIXES, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[header_idx..]
        .find('\n')
        .map(|n| header_idx + n)
        .unwrap_or(text.len());
    Ok((line_start, header_idx, line_end))
}

fn toggle_modifier_edit(
    file: &str,
    text: &str,
    element_name: &str,
    modifier: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let line = &text[line_start..line_end];
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let body = line[indent.len()..].to_string();

    if modifier == "parallel" {
        if let Some(pos) = body.find(" parallel") {
            let mut new_body = body.clone();
            new_body.replace_range(pos..pos + " parallel".len(), "");
            return Ok(TextEdit {
                file: file.to_string(),
                start: line_start,
                end: line_end,
                replacement: format!("{indent}{new_body}"),
            });
        } else if let Some(bpos) = body.find('{') {
            let mut new_body = body.clone();
            let ins = if bpos > 0 && !body[..bpos].ends_with(' ') {
                " parallel "
            } else {
                "parallel "
            };
            new_body.insert_str(bpos, ins);
            return Ok(TextEdit {
                file: file.to_string(),
                start: line_start,
                end: line_end,
                replacement: format!("{indent}{new_body}"),
            });
        }
    }

    let tokens: Vec<&str> = body.split_whitespace().collect();
    let new_tokens: Vec<&str> = if modifier == "standard" {
        if tokens.contains(&"standard") {
            tokens.into_iter().filter(|t| *t != "standard").collect()
        } else {
            let pkg_pos = tokens.iter().position(|t| *t == "library" || *t == "package");
            let mut out = tokens;
            if let Some(pos) = pkg_pos {
                if !out.contains(&"library") {
                    out.insert(pos, "library");
                }
                out.insert(pos, "standard");
            } else {
                out.insert(0, "standard");
            }
            out
        }
    } else if modifier == "library" && tokens.contains(&"library") {
        tokens
            .into_iter()
            .filter(|t| *t != "library" && *t != "standard")
            .collect()
    } else if tokens.contains(&modifier) {
        tokens.into_iter().filter(|t| *t != modifier).collect()
    } else {
        let vis_pos = tokens
            .iter()
            .position(|t| matches!(*t, "public" | "private" | "protected"))
            .map(|p| p + 1)
            .unwrap_or(0);
        let mut out = tokens;
        out.insert(vis_pos, modifier);
        out
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", new_tokens.join(" ")),
    })
}

fn set_visibility_edit(
    file: &str,
    text: &str,
    element_name: &str,
    visibility: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let line = &text[line_start..line_end];
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let mut tokens: Vec<&str> = line[indent.len()..]
        .split_whitespace()
        .filter(|t| !matches!(*t, "public" | "private" | "protected"))
        .collect();
    if let Some(vis) = visibility.filter(|v| !v.is_empty()) {
        tokens.insert(0, vis);
    }
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", tokens.join(" ")),
    })
}

fn header_line_bounds_in_owner(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    element_name: &str,
) -> Result<(usize, usize, usize), CommandError> {
    if let Some(owner) = owner_name.map(str::trim).filter(|o| !o.is_empty()) {
        if let Some(owner_idx) = find_header_index(text, ALL_CONTAINER_PREFIXES, owner) {
            let rest = &text[owner_idx..];
            let brace_rel = rest.find('{');
            let semi_rel = rest.find(';');
            let has_body = matches!((brace_rel, semi_rel), (Some(b), Some(s)) if b < s)
                || matches!((brace_rel, semi_rel), (Some(_), None));
            if has_body {
                if let Some(open_rel) = brace_rel {
                    let open_abs = owner_idx + open_rel;
                    let mut depth = 0usize;
                    let mut close_abs = None;
                    for (rel, ch) in text[open_abs..].char_indices() {
                        match ch {
                            '{' => depth += 1,
                            '}' => {
                                depth -= 1;
                                if depth == 0 {
                                    close_abs = Some(open_abs + rel + 1);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(end_abs) = close_abs {
                        if let Some(rel_idx) = find_header_index(
                            &text[open_abs..end_abs],
                            ALL_CONTAINER_PREFIXES,
                            element_name,
                        ) {
                            let header_idx = open_abs + rel_idx;
                            let line_start =
                                text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
                            let line_end = text[header_idx..]
                                .find('\n')
                                .map(|n| header_idx + n)
                                .unwrap_or(text.len());
                            return Ok((line_start, header_idx, line_end));
                        }
                    }
                }
            }
        }
    }
    header_line_bounds(file, text, element_name)
}

fn set_direction_edit(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    element_name: &str,
    direction: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) =
        header_line_bounds_in_owner(file, text, owner_name, element_name)?;
    let line = &text[line_start..line_end];
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let mut tokens: Vec<&str> = line[indent.len()..]
        .split_whitespace()
        .filter(|t| !matches!(*t, "in" | "out" | "inout"))
        .collect();
    if let Some(dir) = direction.filter(|d| !d.is_empty()) {
        let vis_pos = tokens
            .iter()
            .position(|t| matches!(*t, "public" | "private" | "protected"))
            .map(|p| p + 1)
            .unwrap_or(0);
        tokens.insert(vis_pos, dir);
    }
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", tokens.join(" ")),
    })
}

fn toggle_port_conjugation_edit(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    port_name: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) =
        header_line_bounds_in_owner(file, text, owner_name, port_name)?;
    let line = &text[line_start..line_end];
    let replacement = if let Some(pos) = line.find(": ~") {
        let mut s = line.to_string();
        s.replace_range(pos..pos + 3, ": ");
        s
    } else if let Some(pos) = line.find(": ") {
        let mut s = line.to_string();
        s.replace_range(pos..pos + 2, ": ~");
        s
    } else {
        line.to_string()
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement,
    })
}

fn toggle_def_usage_edit(
    file: &str,
    text: &str,
    element_name: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let rest = &text[header_idx..line_end];
    let mut new_rest = rest.to_string();
    let mut toggled = false;
    for kw in [
        "use case",
        "requirement",
        "constraint",
        "connection",
        "interface",
        "allocation",
        "occurrence",
        "attribute",
        "verification",
        "analysis",
        "viewpoint",
        "rendering",
        "metadata",
        "concern",
        "action",
        "state",
        "part",
        "port",
        "item",
        "enum",
        "flow",
        "calc",
        "case",
        "view",
    ] {
        let def_pat = format!("{kw} def ");
        if new_rest.starts_with(&def_pat) {
            new_rest.replace_range(..def_pat.len(), &format!("{kw} "));
            toggled = true;
            break;
        }
        let use_pat = format!("{kw} ");
        if new_rest.starts_with(&use_pat) {
            new_rest.replace_range(..use_pat.len(), &def_pat);
            toggled = true;
            break;
        }
    }
    if !toggled {
        return Err(CommandError::MissingContainer(
            element_name.to_string(),
            file.to_string(),
        ));
    }
    let indent_and_prefix = &text[line_start..header_idx];
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent_and_prefix}{new_rest}"),
    })
}

fn change_element_kind_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_keyword: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let rest = &text[header_idx..line_end];
    for prefix in ALL_CONTAINER_PREFIXES {
        let pat = format!("{prefix} ");
        if rest.starts_with(&pat) {
            let is_def = prefix.ends_with(" def");
            let target_kw = if is_def && !new_keyword.ends_with(" def") {
                format!("{} def", new_keyword.trim())
            } else {
                new_keyword.trim().to_string()
            };
            let after = &rest[prefix.len()..];
            let indent_and_prefix = &text[line_start..header_idx];
            return Ok(TextEdit {
                file: file.to_string(),
                start: line_start,
                end: line_end,
                replacement: format!("{indent_and_prefix}{target_kw}{after}"),
            });
        }
    }
    Err(CommandError::MissingContainer(
        element_name.to_string(),
        file.to_string(),
    ))
}

fn extract_definition_edit(
    file: &str,
    text: &str,
    package: &str,
    usage_name: &str,
    def_name: &str,
) -> Result<TextEdit, CommandError> {
    let (_line_start, header_idx, line_end) = header_line_bounds(file, text, usage_name)?;
    let rest = &text[header_idx..line_end];
    let kind_kw = rest.split_whitespace().next().unwrap_or("part");
    let def_stmt = format!("    {kind_kw} def {} {{\n    }}\n", format_sysml_name(def_name));
    let step1 = plan_insert_into_container(file, text, &["package"], package, &def_stmt)?;
    let mid = apply_text_edit(text, &step1);
    let step2 = add_specialization_clause(file, &mid, usage_name, ":", &format_sysml_name(def_name))?;
    let final_text = apply_text_edit(&mid, &step2);
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: text.len(),
        replacement: final_text,
    })
}

fn move_element_to_package_edit(
    file: &str,
    text: &str,
    element_name: &str,
    target_package: &str,
) -> Result<TextEdit, CommandError> {
    let (start, end) = find_element_block_span(text, None, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let snippet = text[start..end].to_string();
    let without = format!("{}{}", &text[..start], &text[end..]);
    let insert_edit = plan_insert_into_container(
        file,
        &without,
        &["library package", "package"],
        target_package,
        &snippet,
    )?;
    let final_text = apply_text_edit(&without, &insert_edit);
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: text.len(),
        replacement: final_text,
    })
}

fn set_feature_value_edit(
    file: &str,
    text: &str,
    element_name: &str,
    value_expr: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let expr = value_expr.trim();
    let head = &text[line_start..header_idx];
    let rest = &text[header_idx..line_end];
    let term_rel = rest
        .find('{')
        .or_else(|| rest.find(';'))
        .unwrap_or(rest.len());
    let before_term = &rest[..term_rel];
    let term_tail = &rest[term_rel..];

    let base_before = match before_term.find(" = ") {
        Some(eq) => before_term[..eq].trim_end(),
        None => before_term.trim_end(),
    };
    let updated = if expr.is_empty() {
        format!("{head}{base_before}{term_tail}")
    } else if term_tail.starts_with('{') {
        format!("{head}{base_before} = {expr} {term_tail}")
    } else {
        format!("{head}{base_before} = {expr}{term_tail}")
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: updated,
    })
}

fn update_transition_edit(
    file: &str,
    text: &str,
    source: &str,
    target: &str,
    trigger: &str,
    guard: &str,
    effect: &str,
) -> Result<TextEdit, CommandError> {
    let src_fmt = if source == "start" {
        "start".to_string()
    } else {
        format_sysml_path(source)
    };
    let dst_fmt = if target == "done" {
        "done".to_string()
    } else {
        format_sysml_path(target)
    };

    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("transition ") && trimmed.contains(&src_fmt) && trimmed.contains(&dst_fmt) {
            let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let ending = if line.ends_with('\n') { "\n" } else { "" };
            let trig = if trigger.trim().is_empty() {
                String::new()
            } else {
                format!(" accept {}", trigger.trim())
            };
            let grd = if guard.trim().is_empty() {
                String::new()
            } else {
                format!(" if {}", guard.trim())
            };
            let eff = if effect.trim().is_empty() {
                String::new()
            } else {
                format!(" do {}", effect.trim())
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: offset,
                end: offset + line.len(),
                replacement: format!("{indent}transition first {src_fmt}{trig}{grd}{eff} then {dst_fmt};{ending}"),
            });
        }
        offset += line.len();
    }

    Err(CommandError::MissingContainer(
        format!("transition {source} -> {target}"),
        file.to_string(),
    ))
}

fn update_element_doc_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_doc: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, ALL_CONTAINER_PREFIXES, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let rest = &text[header_idx..];
    let brace_rel = rest.find('{');
    let semi_rel = rest.find(';');
    let is_semi = match (semi_rel, brace_rel) {
        (Some(s), Some(b)) => s < b,
        (Some(_), None) => true,
        _ => false,
    };

    let clean_doc = new_doc.trim().replace("*/", "* /");
    if is_semi {
        let semi_abs = header_idx + semi_rel.unwrap();
        let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let indent: String = text[line_start..header_idx]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        return Ok(TextEdit {
            file: file.to_string(),
            start: semi_abs,
            end: semi_abs + 1,
            replacement: format!(" {{\n{indent}    doc /* {clean_doc} */\n{indent}}}"),
        });
    }

    let open_abs = header_idx
        + brace_rel.ok_or_else(|| {
            CommandError::MissingContainer(element_name.to_string(), file.to_string())
        })?;
    let mut depth = 0usize;
    let mut close_abs = text.len();
    for (rel, ch) in text[open_abs..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close_abs = open_abs + rel;
                    break;
                }
            }
            _ => {}
        }
    }

    let body = &text[open_abs + 1..close_abs];
    if let Some(doc_rel) = body.find("doc /*") {
        if let Some(end_rel) = body[doc_rel..].find("*/") {
            let abs_start = open_abs + 1 + doc_rel;
            let abs_end = abs_start + end_rel + 2;
            return Ok(TextEdit {
                file: file.to_string(),
                start: abs_start,
                end: abs_end,
                replacement: format!("doc /* {clean_doc} */"),
            });
        }
    }

    let insert_at = open_abs + 1;
    let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let indent: String = text[line_start..header_idx]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    Ok(TextEdit {
        file: file.to_string(),
        start: insert_at,
        end: insert_at,
        replacement: format!("\n{indent}    doc /* {clean_doc} */"),
    })
}

fn update_element_short_id_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_short_id: &str,
) -> Result<TextEdit, CommandError> {
    let prefixes = ["requirement def", "requirement", "part def", "part"];
    let header_idx = find_header_index(text, &prefixes, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let line_end = text[header_idx..]
        .find('\n')
        .map(|n| header_idx + n)
        .unwrap_or(text.len());
    let header_line = &text[header_idx..line_end];
    let clean_id = new_short_id.trim();

    if let (Some(lt), Some(gt)) = (header_line.find('<'), header_line.find('>')) {
        if lt < gt {
            let abs_start = header_idx + lt;
            let abs_end = header_idx + gt + 1;
            let replacement = if clean_id.is_empty() {
                String::new()
            } else {
                format!("<'{clean_id}'>")
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: abs_start,
                end: abs_end,
                replacement,
            });
        }
    }

    if let Some(sp) = header_line.find(' ') {
        // Insert after keyword (handling `requirement def` too)
        let kw_end = if header_line.starts_with("requirement def ") {
            "requirement def ".len()
        } else if header_line.starts_with("part def ") {
            "part def ".len()
        } else {
            sp + 1
        };
        let insert_at = header_idx + kw_end;
        return Ok(TextEdit {
            file: file.to_string(),
            start: insert_at,
            end: insert_at,
            replacement: if clean_id.is_empty() {
                String::new()
            } else {
                format!("<'{clean_id}'> ")
            },
        });
    }

    Err(CommandError::MissingContainer(
        element_name.to_string(),
        file.to_string(),
    ))
}

fn update_succession_guard_edit(
    file: &str,
    text: &str,
    source: &str,
    target: &str,
    new_guard: &str,
) -> Result<TextEdit, CommandError> {
    let src_fmt = if source == "start" {
        "start".to_string()
    } else {
        format_sysml_path(source)
    };
    let dst_fmt = if target == "done" {
        "done".to_string()
    } else {
        format_sysml_path(target)
    };
    let guard_trimmed = new_guard.trim();

    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let has_first = trimmed.starts_with("first ") || trimmed.starts_with("succession ");
        if has_first && trimmed.contains(&src_fmt) && trimmed.contains(&dst_fmt) {
            let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let ending = if line.ends_with('\n') { "\n" } else { "" };
            let replacement = if guard_trimmed.is_empty() {
                format!("{indent}first {src_fmt} then {dst_fmt};{ending}")
            } else {
                format!("{indent}first {src_fmt} if {guard_trimmed} then {dst_fmt};{ending}")
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: offset,
                end: offset + line.len(),
                replacement,
            });
        }
        offset += line.len();
    }

    Err(CommandError::MissingContainer(
        format!("{source} -> {target}"),
        file.to_string(),
    ))
}

fn update_part_type_edit(
    file: &str,
    text: &str,
    part_name: &str,
    new_type: &str,
    multiplicity: Option<u32>,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["part"], part_name)
        .ok_or_else(|| CommandError::MissingContainer(part_name.to_string(), file.to_string()))?;
    let line_start = text[..header_idx].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line_end = text[header_idx..]
        .find('\n')
        .map(|n| header_idx + n)
        .unwrap_or(text.len());
    let line = &text[line_start..line_end];
    let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    let suffix = if line.trim_end().ends_with('{') {
        " {"
    } else {
        ";"
    };
    let pname = format_sysml_name(part_name);
    let type_part = if new_type.trim().is_empty() {
        String::new()
    } else {
        format!(" : {}", format_sysml_name(new_type))
    };
    let mult_part = multiplicity
        .map(|m| format!(" [{m}]"))
        .unwrap_or_default();

    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}part {pname}{type_part}{mult_part}{suffix}"),
    })
}

fn replace_sysml_name_tokens(text: &str, old_name: &str, new_name: &str) -> String {
    let clean_old = old_name.trim().trim_matches('\'');
    let clean_new = new_name.trim().trim_matches('\'');
    if clean_old.is_empty() || clean_old == clean_new {
        return text.to_string();
    }
    let formatted_new = format_sysml_name(clean_new);
    let quoted_old = format!("'{clean_old}'");

    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i..].starts_with(&quoted_old) {
            out.push_str(&formatted_new);
            i += quoted_old.len();
            continue;
        }
        if text[i..].starts_with(clean_old) {
            let prev_ok = text[..i].chars().next_back().is_none_or(|c| !is_ident(c));
            let after_idx = i + clean_old.len();
            let next_ok = text[after_idx..]
                .chars()
                .next()
                .is_none_or(|c| !is_ident(c));
            if prev_ok && next_ok {
                out.push_str(&formatted_new);
                i = after_idx;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_inserts_part_usage_and_undo_restores_exact_source() {
        let initial = "package P {\n    part def Rover {\n    }\n}\n";
        let cmd = SyssurCommand::CreatePartUsage {
            file: "rover.sysml".into(),
            owner_def: "Rover".into(),
            name: "sensor".into(),
            type_def: "Lidar".into(),
        };
        let edit = plan_text_edit(&cmd, initial).unwrap();
        let updated = apply_text_edit(initial, &edit);
        assert!(updated.contains("part sensor : Lidar;"));

        let mut history = CommandHistory::default();
        history.record(HistoryEntry {
            summary: cmd.summary(),
            file: "rover.sysml".into(),
            before: initial.into(),
            after: updated.clone(),
        });
        assert_eq!(history.undo().unwrap().before, initial);
        assert_eq!(history.redo().unwrap().after, updated);
    }

    #[test]
    fn supports_action_flow_views_guards_and_quoted_names() {
        let initial = "package 'System Behavior' {\n    action 'Visitor Story' {\n        action 'Step One';\n    }\n}\n";
        let add_decide = SyssurCommand::CreateControlNode {
            file: "b.sysml".into(),
            owner_action: "Visitor Story".into(),
            kind: "decide".into(),
            name: "decide1".into(),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&add_decide, initial).unwrap());
        assert!(s1.contains("decide decide1;"));

        let add_succ = SyssurCommand::CreateSuccession {
            file: "b.sysml".into(),
            owner_action: "Visitor Story".into(),
            source: "decide1".into(),
            target: "Step One".into(),
            guard: Some("timeElapsed == false".into()),
        };
        let s2 = apply_text_edit(&s1, &plan_text_edit(&add_succ, &s1).unwrap());
        assert!(s2.contains("first decide1 if timeElapsed == false then 'Step One';"));

        let upd_guard = SyssurCommand::UpdateSuccessionGuard {
            file: "b.sysml".into(),
            source: "decide1".into(),
            target: "Step One".into(),
            new_guard: "time <= 5".into(),
        };
        let s3 = apply_text_edit(&s2, &plan_text_edit(&upd_guard, &s2).unwrap());
        assert!(s3.contains("first decide1 if time <= 5 then 'Step One';"));

        let add_view = SyssurCommand::CreateView {
            file: "b.sysml".into(),
            package: "System Behavior".into(),
            name: "Visitor Arrival".into(),
            view_kind: "ActionFlowView".into(),
            expose: vec!["'System Behavior'::**".into()],
        };
        let s4 = apply_text_edit(&s3, &plan_text_edit(&add_view, &s3).unwrap());
        assert!(s4.contains("view 'Visitor Arrival' : ActionFlowView"));

        let rename = SyssurCommand::RenameElement {
            file: "b.sysml".into(),
            old_name: "Step One".into(),
            new_name: "Walk up to door".into(),
        };
        let s5 = apply_text_edit(&s4, &plan_text_edit(&rename, &s4).unwrap());
        assert!(s5.contains("'Walk up to door'"));
        assert!(!s5.contains("'Step One'"));
    }

    #[test]
    fn expands_semicolon_part_when_updating_doc_or_inserting_child() {
        let initial = "package 'System Structure' {\n    part 'Doorbell System' {\n        part Chime;\n    }\n}\n";
        let doc_cmd = SyssurCommand::UpdateElementDoc {
            file: "s.sysml".into(),
            element_name: "Chime".into(),
            new_doc: "Produces chime tones".into(),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&doc_cmd, initial).unwrap());
        assert!(s1.contains("part Chime {\n"));
        assert!(s1.contains("doc /* Produces chime tones */"));
    }

    #[test]
    fn deletes_nested_package_and_elements_and_transforms_clause7_constructs() {
        let initial = r#"package PkgA {
    part def Rover {
        port pwr : PowerPort;
    }
    part rover1 : Rover;
}

package PkgB {
    state def Modes {
        state Off;
        state On;
    }
}
"#;
        // 1. Delete whole PkgA cleanly
        let del_pkg = SyssurCommand::DeleteElement {
            file: "m.sysml".into(),
            kind_hint: Some("package".into()),
            name: "PkgA".into(),
        };
        let after_del = apply_text_edit(initial, &plan_text_edit(&del_pkg, initial).unwrap());
        assert!(!after_del.contains("PkgA"));
        assert!(after_del.contains("package PkgB"));

        // 2. Toggle modifier `abstract` and Def<->Usage on `Rover`
        let mod_cmd = SyssurCommand::ToggleModifier {
            file: "m.sysml".into(),
            element_name: "Rover".into(),
            modifier: "abstract".into(),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&mod_cmd, initial).unwrap());
        assert!(s1.contains("abstract part def Rover"));

        let conj_cmd = SyssurCommand::TogglePortConjugation {
            file: "m.sysml".into(),
            owner_name: None,
            port_name: "pwr".into(),
        };
        let s2 = apply_text_edit(&s1, &plan_text_edit(&conj_cmd, &s1).unwrap());
        assert!(s2.contains("port pwr : ~PowerPort;"));

        let def_use = SyssurCommand::ToggleDefUsage {
            file: "m.sysml".into(),
            element_name: "Modes".into(),
        };
        let s3 = apply_text_edit(&s2, &plan_text_edit(&def_use, &s2).unwrap());
        assert!(s3.contains("state Modes {"));

        let kind_cmd = SyssurCommand::ChangeElementKind {
            file: "m.sysml".into(),
            element_name: "rover1".into(),
            new_keyword: "item".into(),
        };
        let s4 = apply_text_edit(&s3, &plan_text_edit(&kind_cmd, &s3).unwrap());
        assert!(s4.contains("item rover1 : Rover;"));

        let mv_cmd = SyssurCommand::MoveElementToPackage {
            file: "m.sysml".into(),
            element_name: "rover1".into(),
            target_package: "PkgB".into(),
        };
        let s5 = apply_text_edit(&s4, &plan_text_edit(&mv_cmd, &s4).unwrap());
        let b_idx = s5.find("package PkgB").unwrap();
        assert!(s5[b_idx..].contains("item rover1 : Rover;"));
    }

    #[test]
    fn creates_updates_and_deletes_block_attributes_and_specializes() {
        let initial = r#"package P {
    part def BaseVehicle {
        attribute weight : Real = 100.0;
    }
    part def Rover {
        attribute mass : Real = 25.0;
    }
    part unitA : Rover;
}
"#;
        // 1. Add attribute to Rover
        let add_cmd = SyssurCommand::CreateAttribute {
            file: "p.sysml".into(),
            owner_name: "Rover".into(),
            name: "maxSpeed".into(),
            type_name: Some("Real".into()),
            value_expr: Some("5.5".into()),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&add_cmd, initial).unwrap());
        assert!(s1.contains("attribute maxSpeed : Real = 5.5;"));

        // 2. Update owned attribute on Rover
        let upd_cmd = SyssurCommand::UpdateAttribute {
            file: "p.sysml".into(),
            owner_name: "Rover".into(),
            old_name: "mass".into(),
            new_name: "dryMass".into(),
            type_name: Some("Real".into()),
            value_expr: Some("30.0".into()),
        };
        let s2 = apply_text_edit(&s1, &plan_text_edit(&upd_cmd, &s1).unwrap());
        assert!(s2.contains("attribute dryMass : Real = 30.0;"));
        assert!(!s2.contains("attribute mass"));

        // 3. Override inherited attribute locally on semicolon part usage `unitA`
        let redef_cmd = SyssurCommand::UpdateAttribute {
            file: "p.sysml".into(),
            owner_name: "unitA".into(),
            old_name: "maxSpeed".into(),
            new_name: "maxSpeed".into(),
            type_name: Some("Real".into()),
            value_expr: Some("8.0".into()),
        };
        let s3 = apply_text_edit(&s2, &plan_text_edit(&redef_cmd, &s2).unwrap());
        assert!(s3.contains("part unitA : Rover {"));
        assert!(s3.contains("attribute redefines maxSpeed : Real = 8.0;"));

        // 4. Specialize BaseVehicle from Rover
        let spec_cmd = SyssurCommand::UpdatePartDefSpecializes {
            file: "p.sysml".into(),
            def_name: "Rover".into(),
            specializes: "BaseVehicle".into(),
        };
        let s4 = apply_text_edit(&s3, &plan_text_edit(&spec_cmd, &s3).unwrap());
        assert!(s4.contains("part def Rover :> BaseVehicle {"));

        // 5. Delete attribute from Rover
        let del_cmd = SyssurCommand::DeleteAttribute {
            file: "p.sysml".into(),
            owner_name: "Rover".into(),
            attr_name: "dryMass".into(),
        };
        let s5 = apply_text_edit(&s4, &plan_text_edit(&del_cmd, &s4).unwrap());
        assert!(!s5.contains("dryMass"));
        assert!(s5.contains("attribute maxSpeed : Real = 5.5;"));
    }

    #[test]
    fn delete_span_removes_connection_line_cleanly() {
        let initial = "package P {\n    part def Sys {\n        part a;\n        part b;\n        connect a.p to b.q;\n    }\n}\n";
        let stmt = "connect a.p to b.q;";
        let start = initial.find(stmt).unwrap();
        let end = start + stmt.len();
        let cmd = SyssurCommand::DeleteSpan {
            file: "p.sysml".into(),
            start,
            end,
            label: "Connection".into(),
        };
        let edited = apply_text_edit(initial, &plan_text_edit(&cmd, initial).unwrap());
        assert_eq!(
            edited,
            "package P {\n    part def Sys {\n        part a;\n        part b;\n    }\n}\n"
        );
    }

    #[test]
    fn create_relationship_preserves_dotted_port_paths() {
        let initial = "package P {\n    part def Sys {\n        part battery;\n        part motor;\n    }\n}\n";
        let cmd = SyssurCommand::CreateRelationship {
            file: "p.sysml".into(),
            owner_scope: "Sys".into(),
            kind: "flow".into(),
            source: "battery.powerOut".into(),
            target: "motor.powerIn".into(),
            label: None,
            guard: None,
        };
        let edited = apply_text_edit(initial, &plan_text_edit(&cmd, initial).unwrap());
        assert!(
            edited.contains("flow from battery.powerOut to motor.powerIn;"),
            "expected unquoted dotted path, got:\n{edited}"
        );
    }

    #[test]
    fn set_direction_cycles_in_out_inout_none_scoped_to_owner() {
        let initial = r#"package P {
    port def PowerPort;
    part def Source {
        port pwr : PowerPort;
    }
    part def Sink {
        port pwr : PowerPort;
    }
}
"#;
        let to_in = SyssurCommand::SetDirection {
            file: "p.sysml".into(),
            owner_name: Some("Sink".into()),
            element_name: "pwr".into(),
            direction: Some("in".into()),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&to_in, initial).unwrap());
        let src_start = s1.find("part def Source").unwrap();
        let sink_start = s1.find("part def Sink").unwrap();
        assert!(s1[src_start..sink_start].contains("        port pwr : PowerPort;"));
        assert!(s1[sink_start..].contains("in port pwr : PowerPort;"));

        let to_out = SyssurCommand::SetDirection {
            file: "p.sysml".into(),
            owner_name: Some("Sink".into()),
            element_name: "pwr".into(),
            direction: Some("out".into()),
        };
        let s2 = apply_text_edit(&s1, &plan_text_edit(&to_out, &s1).unwrap());
        assert!(s2[sink_start..].contains("out port pwr : PowerPort;"));

        let to_inout = SyssurCommand::SetDirection {
            file: "p.sysml".into(),
            owner_name: Some("Sink".into()),
            element_name: "pwr".into(),
            direction: Some("inout".into()),
        };
        let s3 = apply_text_edit(&s2, &plan_text_edit(&to_inout, &s2).unwrap());
        assert!(s3[sink_start..].contains("inout port pwr : PowerPort;"));

        let to_none = SyssurCommand::SetDirection {
            file: "p.sysml".into(),
            owner_name: Some("Sink".into()),
            element_name: "pwr".into(),
            direction: None,
        };
        let s4 = apply_text_edit(&s3, &plan_text_edit(&to_none, &s3).unwrap());
        assert!(s4[sink_start..].contains("        port pwr : PowerPort;"));
    }

    #[test]
    fn edits_view_type_expose_filter_rendering_and_viewpoints() {
        let initial = r#"package V {
    viewpoint vpSec;
    view def BaseV;
    view myView;
}
"#;
        let set_type = SyssurCommand::SetViewType {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            is_def: false,
            base_view: Some("BaseV".into()),
        };
        let s1 = apply_text_edit(initial, &plan_text_edit(&set_type, initial).unwrap());
        assert!(s1.contains("view myView : BaseV;"), "got:\n{s1}");

        let expose = SyssurCommand::ExposeInView {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            target_pattern: "V::*".into(),
        };
        let s2 = apply_text_edit(&s1, &plan_text_edit(&expose, &s1).unwrap());
        assert!(s2.contains("expose V::*;"), "got:\n{s2}");

        let add_filter = SyssurCommand::AddViewFilter {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            filter_expr: "@SysML::PartUsage".into(),
        };
        let s3 = apply_text_edit(&s2, &plan_text_edit(&add_filter, &s2).unwrap());
        assert!(s3.contains("filter @SysML::PartUsage;"), "got:\n{s3}");

        let set_render = SyssurCommand::SetViewRendering {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            rendering: Some("asElementDiagram".into()),
        };
        let s4 = apply_text_edit(&s3, &plan_text_edit(&set_render, &s3).unwrap());
        assert!(s4.contains("render asElementDiagram;"), "got:\n{s4}");

        let replace_render = SyssurCommand::SetViewRendering {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            rendering: Some("asTreeDiagram".into()),
        };
        let s5 = apply_text_edit(&s4, &plan_text_edit(&replace_render, &s4).unwrap());
        assert!(!s5.contains("asElementDiagram"), "got:\n{s5}");
        assert!(s5.contains("render asTreeDiagram;"), "got:\n{s5}");

        let add_vp = SyssurCommand::AddViewSatisfyViewpoint {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            viewpoint: "vpSec".into(),
        };
        let s6 = apply_text_edit(&s5, &plan_text_edit(&add_vp, &s5).unwrap());
        assert!(s6.contains("satisfy vpSec;"), "got:\n{s6}");

        let rm_expose = SyssurCommand::RemoveExposeInView {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            target_pattern: "V::*".into(),
        };
        let s7 = apply_text_edit(&s6, &plan_text_edit(&rm_expose, &s6).unwrap());
        assert!(!s7.contains("expose V::*;"), "got:\n{s7}");

        let rm_filter = SyssurCommand::RemoveViewFilter {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            filter_expr: "@SysML::PartUsage".into(),
        };
        let s8 = apply_text_edit(&s7, &plan_text_edit(&rm_filter, &s7).unwrap());
        assert!(!s8.contains("filter @SysML::PartUsage;"), "got:\n{s8}");

        let clear_render = SyssurCommand::SetViewRendering {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            rendering: None,
        };
        let s9 = apply_text_edit(&s8, &plan_text_edit(&clear_render, &s8).unwrap());
        assert!(!s9.contains("render asTreeDiagram;"), "got:\n{s9}");

        let rm_vp = SyssurCommand::RemoveViewSatisfyViewpoint {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            viewpoint: "vpSec".into(),
        };
        let s10 = apply_text_edit(&s9, &plan_text_edit(&rm_vp, &s9).unwrap());
        assert!(!s10.contains("satisfy vpSec;"), "got:\n{s10}");

        let clear_type = SyssurCommand::SetViewType {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            is_def: false,
            base_view: None,
        };
        let s11 = apply_text_edit(&s10, &plan_text_edit(&clear_type, &s10).unwrap());
        assert!(!s11.contains(": BaseV"), "got:\n{s11}");

        // SetViewLayout: insert into bodyless view, replace in-place, and clear
        let bodyless = "package V {\n    view myView : GeneralView;\n}\n";
        let set_lay1 = SyssurCommand::SetViewLayout {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            layout_data: Some("v1;dir=TB;n:V::A@10,20".into()),
        };
        let l1 = apply_text_edit(bodyless, &plan_text_edit(&set_lay1, bodyless).unwrap());
        assert!(
            l1.contains(r#"@DiagramLayout { data = "v1;dir=TB;n:V::A@10,20"; }"#),
            "got:\n{l1}"
        );

        let set_lay2 = SyssurCommand::SetViewLayout {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            layout_data: Some("v1;dir=LR;n:V::B@-5,12[180x80]".into()),
        };
        let l2 = apply_text_edit(&l1, &plan_text_edit(&set_lay2, &l1).unwrap());
        assert!(!l2.contains("V::A@10,20"), "old layout should be replaced:\n{l2}");
        assert!(
            l2.contains(r#"@DiagramLayout { data = "v1;dir=LR;n:V::B@-5,12[180x80]"; }"#),
            "got:\n{l2}"
        );

        let clear_lay = SyssurCommand::SetViewLayout {
            file: "v.sysml".into(),
            view_name: "myView".into(),
            layout_data: None,
        };
        let l3 = apply_text_edit(&l2, &plan_text_edit(&clear_lay, &l2).unwrap());
        assert!(!l3.contains("@DiagramLayout"), "got:\n{l3}");
    }
}
