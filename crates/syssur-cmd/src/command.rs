use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEdit {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

impl TextEdit {
    /// Creates a zero-span no-op edit targeting `file`.
    pub(crate) fn noop(file: &str) -> Self {
        Self {
            file: file.to_string(),
            start: 0,
            end: 0,
            replacement: String::new(),
        }
    }
}

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("target file '{0}' not found")]
    MissingFile(String),
    #[error("container '{0}' not found in '{1}'")]
    MissingContainer(String, String),
    #[error("invalid operation: {0}")]
    InvalidOperation(String),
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
            Self::CreateView {
                name, view_kind, ..
            } => format!("view {name} : {view_kind}"),
            Self::ExposeInView {
                view_name,
                target_pattern,
                ..
            } => {
                format!("{view_name}: expose {target_pattern}")
            }
            Self::RemoveExposeInView {
                view_name,
                target_pattern,
                ..
            } => {
                format!("{view_name}: unexpose {target_pattern}")
            }
            Self::AddViewFilter {
                view_name,
                filter_expr,
                ..
            } => {
                format!("{view_name}: filter {filter_expr}")
            }
            Self::RemoveViewFilter {
                view_name,
                filter_expr,
                ..
            } => {
                format!("{view_name}: remove filter {filter_expr}")
            }
            Self::SetViewRendering {
                view_name,
                rendering,
                ..
            } => match rendering {
                Some(r) => format!("{view_name}: render {r}"),
                None => format!("{view_name}: clear render"),
            },
            Self::SetViewLayout {
                view_name,
                layout_data,
                ..
            } => match layout_data {
                Some(_) => format!("{view_name}: save layout"),
                None => format!("{view_name}: clear layout"),
            },
            Self::AddViewSatisfyViewpoint {
                view_name,
                viewpoint,
                ..
            } => {
                format!("{view_name}: satisfy {viewpoint}")
            }
            Self::RemoveViewSatisfyViewpoint {
                view_name,
                viewpoint,
                ..
            } => {
                format!("{view_name}: remove satisfy {viewpoint}")
            }
            Self::SetViewType {
                view_name,
                is_def,
                base_view,
                ..
            } => {
                let op = if *is_def { ":>" } else { ":" };
                match base_view {
                    Some(b) if !b.trim().is_empty() => format!("{view_name} {op} {b}"),
                    _ => format!("{view_name}: clear base view"),
                }
            }
            Self::CreatePartDef { name, .. } => format!("part def {name}"),
            Self::CreatePartUsage {
                owner_def,
                name,
                type_def,
                ..
            } => {
                format!("{owner_def}: part {name} : {type_def}")
            }
            Self::CreatePort {
                owner_def,
                name,
                port_def,
                conjugated,
                ..
            } => {
                let tilde = if *conjugated { "~" } else { "" };
                format!("{owner_def}: port {name} : {tilde}{port_def}")
            }
            Self::CreateConnection { source, target, .. } => {
                format!("connect {source} to {target}")
            }
            Self::CreateInterface {
                name,
                interface_def,
                ..
            } => {
                format!("interface {name} : {interface_def}")
            }
            Self::CreateAction {
                container,
                name,
                is_def,
                ..
            } => {
                let kw = if *is_def { "action def" } else { "action" };
                format!("{container}: {kw} {name}")
            }
            Self::CreateControlNode {
                owner_action,
                kind,
                name,
                ..
            } => {
                format!("{owner_action}: {kind} {name}")
            }
            Self::CreateSuccession {
                source,
                target,
                guard,
                ..
            } => match guard {
                Some(g) => format!("first {source} if {g} then {target}"),
                None => format!("first {source} then {target}"),
            },
            Self::CreateRequirement { name, is_usage, .. } => {
                let kw = if *is_usage {
                    "requirement"
                } else {
                    "requirement def"
                };
                format!("{kw} {name}")
            }
            Self::LinkSatisfy {
                requirement,
                by_target,
                ..
            } => {
                format!("satisfy {requirement} by {by_target}")
            }
            Self::RenameElement {
                old_name, new_name, ..
            } => {
                format!("rename {old_name} -> {new_name}")
            }
            Self::UpdateElementDoc { element_name, .. } => {
                format!("update doc on {element_name}")
            }
            Self::UpdateElementShortId {
                element_name,
                new_short_id,
                ..
            } => {
                format!("set id <'{new_short_id}'> on {element_name}")
            }
            Self::UpdateSuccessionGuard {
                source,
                target,
                new_guard,
                ..
            } => {
                if new_guard.trim().is_empty() {
                    format!("clear guard {source} -> {target}")
                } else {
                    format!("guard {source} -> {target}: {new_guard}")
                }
            }
            Self::UpdatePartUsageType {
                part_name,
                new_type,
                ..
            } => {
                format!("set {part_name} : {new_type}")
            }
            Self::DeleteElement { name, .. } => format!("delete {name}"),
            Self::CreateSysmlElement {
                keyword,
                is_def,
                name,
                ..
            } => {
                let d = if *is_def { " def" } else { "" };
                format!("{keyword}{d} {name}")
            }
            Self::CreateStateTransition { source, target, .. } => {
                format!("transition {source} -> {target}")
            }
            Self::CreateRelationship {
                kind,
                source,
                target,
                ..
            } => {
                format!("{kind} {source} -> {target}")
            }
            Self::ToggleModifier {
                element_name,
                modifier,
                ..
            } => {
                format!("toggle {modifier} on {element_name}")
            }
            Self::SetVisibility {
                element_name,
                visibility,
                ..
            } => {
                format!("visibility {:?} on {element_name}", visibility)
            }
            Self::SetDirection {
                element_name,
                direction,
                ..
            } => {
                format!("direction {:?} on {element_name}", direction)
            }
            Self::TogglePortConjugation { port_name, .. } => {
                format!("toggle ~ on {port_name}")
            }
            Self::ToggleDefUsage { element_name, .. } => {
                format!("toggle def/usage on {element_name}")
            }
            Self::ChangeElementKind {
                element_name,
                new_keyword,
                ..
            } => {
                format!("convert {element_name} to {new_keyword}")
            }
            Self::ExtractDefinition {
                usage_name,
                def_name,
                ..
            } => {
                format!("extract def {def_name} from {usage_name}")
            }
            Self::MoveElementToPackage {
                element_name,
                target_package,
                ..
            } => {
                format!("move {element_name} -> {target_package}")
            }
            Self::SetFeatureValue {
                element_name,
                value_expr,
                ..
            } => {
                format!("set {element_name} = {value_expr}")
            }
            Self::UpdateTransition { source, target, .. } => {
                format!("update transition {source} -> {target}")
            }
            Self::CreateAttribute {
                owner_name, name, ..
            } => {
                format!("{owner_name}: attribute {name}")
            }
            Self::UpdateAttribute {
                owner_name,
                old_name,
                new_name,
                ..
            } => {
                if old_name == new_name {
                    format!("{owner_name}: update attribute {new_name}")
                } else {
                    format!("{owner_name}: attribute {old_name} -> {new_name}")
                }
            }
            Self::DeleteAttribute {
                owner_name,
                attr_name,
                ..
            } => {
                format!("{owner_name}: delete attribute {attr_name}")
            }
            Self::UpdatePartDefSpecializes {
                def_name,
                specializes,
                ..
            } => {
                if specializes.trim().is_empty() {
                    format!("clear specialization on {def_name}")
                } else {
                    format!("{def_name} :> {specializes}")
                }
            }
            Self::DeleteSpan { label, .. } => format!("delete {label}"),
            Self::AddPackageImport {
                package_name,
                target,
                ..
            } => {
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
