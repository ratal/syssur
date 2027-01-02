//! Right-side tabbed inspector panel (`[Details | .sysml Code]`).
//! Supports full OMG SysML v2 Clause 7 property editing, modifiers, visibility/direction,
//! Def<->Usage transformation, deletion, and live `.sysml` text editing.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::Ui;
use std::collections::{BTreeMap, BTreeSet};
use syssur_cmd::SyssurCommand;
use syssur_collab::ProjectCollab;
use syssur_lang::{LibraryCategory, LibrarySymbol};
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{
    DefinitionGraph, DiagnosticFix, ElementId, InstancePath, PortDirection, RelationshipKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Details,
    Code,
    Ai,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum SelectedTarget {
    #[default]
    None,
    Node {
        path: InstancePath,
        element_id: ElementId,
    },
    Port {
        node_key: String,
        owner_label: String,
        port_name: String,
        port_type: Option<String>,
        direction: PortDirection,
        is_conjugated: bool,
        side: Option<PortSide>,
        file: String,
    },
    Element(ElementId),
    Edge {
        name: Option<String>,
        source: String,
        target: String,
        source_port: Option<String>,
        target_port: Option<String>,
        kind: RelationshipKind,
        type_name: Option<String>,
        owner_scope: Option<String>,
        trigger: Option<String>,
        guard: Option<String>,
        effect: Option<String>,
        span: Option<syssur_model::Span>,
        file: String,
    },
    LibraryItem {
        rel_path: String,
        package_name: String,
        symbol_name: Option<String>,
        category: LibraryCategory,
    },
}

#[derive(Clone, Debug, Default)]
pub struct InspectorDraft {
    synced_key: String,
    pub name: String,
    pub short_id: String,
    pub doc: String,
    pub type_name: String,
    pub multiplicity: String,
    pub value_expr: String,
    pub specializes: String,
    pub view_base: String,
    pub view_rendering: String,
    pub new_expose: String,
    pub new_filter: String,
    pub new_viewpoint: String,
    pub attr_drafts: BTreeMap<String, (String, String, String)>,
    pub new_attr_name: String,
    pub new_attr_type: String,
    pub new_attr_value: String,
    pub new_port_name: String,
    pub new_port_type: String,
    pub new_port_conjugated: bool,
    pub editing_attr: Option<String>,
    pub adding_attr: bool,
    pub adding_port: bool,
    pub doc_expanded: bool,
    pub trigger: String,
    pub guard: String,
    pub effect: String,
    pub diag_panel_height: f32,
    pub code_search: String,
    pub code_search_case_sensitive: bool,
    pub code_search_index: usize,
    pub code_search_scroll_pending: bool,
    pub code_search_focus_req: bool,
    pub code_editor: crate::ui::code_editor::CodeEditorState,
}

impl InspectorDraft {
    pub fn invalidate(&mut self) {
        self.synced_key.clear();
    }
}

pub enum InspectorAction {
    ApplyCommand(SyssurCommand),
    MovePort {
        node_key: String,
        port_name: String,
        placement: Option<PortPlacement>,
    },
    ArmPortWire {
        node_key: String,
        port_name: String,
    },
    EditFileText {
        file: String,
        text: String,
        immediate: bool,
    },
    ReplaceWorkspaceText {
        query: String,
        replacement: String,
        case_sensitive: bool,
        target: crate::ui::code_editor::WorkspaceReplaceTarget,
    },
    ApplyDiagnosticFix(DiagnosticFix),
    JumpToSpan {
        file: String,
        start: usize,
        end: usize,
    },
    FormatFile {
        file: String,
    },
    SelectFile(String),
    JumpToCode(String),
    OpenCodeTab,
    OpenView(ElementId),
    Llm(crate::llm::LlmUiAction),
}

mod details;
mod details_tab;
mod resolve;
mod view_editor;
mod widgets;

use details::render_element_details;
pub(crate) use resolve::element_source_span;
use resolve::resolve_details;
use widgets::{
    kind_badge_color, pill_badge, property_row, section_card, segmented_tabs,
    singleline_commit_field,
};

pub(crate) struct InspectorContext<'a> {
    pub selected: &'a SelectedTarget,
    pub graph: &'a DefinitionGraph,
    pub active_layout: Option<&'a LayoutOutput>,
    pub collab: &'a ProjectCollab,
    pub external_libraries: &'a BTreeMap<String, String>,
    pub cached_lib_symbols: &'a BTreeMap<String, Vec<LibrarySymbol>>,
    pub active_file: &'a str,
    pub read_only_files: &'a BTreeSet<String>,
    pub editor_settings: &'a crate::app::EditorSettings,
    pub llm_context_badge: &'a str,
    pub can_undo_ai: bool,
    pub locale: Locale,
}

pub(crate) fn show_inspector_panel(
    ui: &mut Ui,
    tab: &mut InspectorTab,
    draft: &mut InspectorDraft,
    llm: &mut crate::llm::LlmAssistantState,
    ins_ctx: &InspectorContext<'_>,
) -> Option<InspectorAction> {
    let InspectorContext {
        selected,
        graph,
        active_layout,
        collab,
        external_libraries,
        cached_lib_symbols,
        active_file,
        read_only_files,
        editor_settings,
        llm_context_badge,
        can_undo_ai,
        locale,
    } = *ins_ctx;
    let palette = ThemePalette::from_visuals(ui.visuals());
    let lbl_details = tr(locale, TextKey::TabDetails);
    let lbl_code = tr(locale, TextKey::TabCodeEditor);
    let lbl_ai = tr(locale, TextKey::TabAi);
    segmented_tabs(
        ui,
        tab,
        &[
            (InspectorTab::Details, lbl_details, None),
            (InspectorTab::Code, lbl_code, None),
            (InspectorTab::Ai, lbl_ai, None),
        ],
        &palette,
    );
    ui.add_space(4.0);

    match tab {
        InspectorTab::Details => show_details_tab(
            ui,
            selected,
            draft,
            graph,
            active_layout,
            external_libraries,
            locale,
        ),
        InspectorTab::Code => crate::ui::code_editor::show_code_tab(
            ui,
            draft,
            &crate::ui::code_editor::CodeTabContext {
                selected,
                graph,
                collab,
                external_libraries,
                cached_lib_symbols,
                active_file,
                read_only_files,
                editor_settings,
                locale,
            },
        ),
        InspectorTab::Ai => {
            crate::llm::ui::show_ai_tab(ui, llm, llm_context_badge, can_undo_ai, locale)
                .map(InspectorAction::Llm)
        }
    }
}

pub fn relationship_kind_info(
    kind: RelationshipKind,
) -> (&'static str, &'static str, &'static str) {
    match kind {
        RelationshipKind::Connection => (
            "Connection",
            "connect",
            "Structural link binding two compatible parts or ports",
        ),
        RelationshipKind::Interface => (
            "Interface",
            "interface",
            "Typed port-to-port interaction defined by an interface def",
        ),
        RelationshipKind::Flow => (
            "Item Flow",
            "flow",
            "Transfer of items, energy, or signals between ports/features",
        ),
        RelationshipKind::SuccessionFlow => (
            "Succession Flow",
            "succession flow",
            "Sequential transfer of items across ordered behavioral steps",
        ),
        RelationshipKind::Message => (
            "Message",
            "message",
            "Interaction message between sequence lifelines",
        ),
        RelationshipKind::Binding => (
            "Binding Connector",
            "bind",
            "Asserts value or feature equality between two endpoints",
        ),
        RelationshipKind::Allocate => (
            "Allocation",
            "allocate",
            "Maps a logical or behavioral element onto a physical structure",
        ),
        RelationshipKind::Dependency => (
            "Dependency",
            "dependency",
            "Client element depends on supplier specification or contract",
        ),
        RelationshipKind::Specialization => (
            "Specialization",
            ":>",
            "Subclass/subdefinition inheritance of features and constraints",
        ),
        RelationshipKind::FeatureTyping => (
            "Defined By (Feature Typing)",
            ":",
            "Types a usage or feature by a definition (Clause 7.6.1 Table 4)",
        ),
        RelationshipKind::Subsetting => (
            "Subsetting",
            ":>",
            "Usage specializes and narrows a broader typed feature",
        ),
        RelationshipKind::Redefinition => (
            "Redefinition",
            ":>>",
            "Overrides an inherited feature's name, type, or value",
        ),
        RelationshipKind::ReferenceSubsetting => (
            "Reference Subsetting",
            "::>",
            "References another feature without owning a distinct part",
        ),
        RelationshipKind::Composition => (
            "Composition",
            "part",
            "Whole-part structural ownership containment relationship",
        ),
        RelationshipKind::Succession => (
            "Control Succession",
            "then / first ... then",
            "Temporal ordering between action nodes in an ActionFlow",
        ),
        RelationshipKind::Transition => (
            "State Transition",
            "transition",
            "Event-triggered behavioral transition with optional guard/effect",
        ),
        RelationshipKind::Satisfy => (
            "Satisfy Requirement",
            "satisfy",
            "Declares that a design element fulfills a stated requirement",
        ),
        RelationshipKind::Verify => (
            "Verify Requirement",
            "verify",
            "Declares that a verification case tests requirement compliance",
        ),
        RelationshipKind::Annotation => (
            "Annotation",
            "about",
            "Dashed link connecting a comment or documentation note to an annotated element",
        ),
        RelationshipKind::Import => (
            "Package Import",
            "import",
            "Dashed dependency with open arrowhead importing members from a package",
        ),
        RelationshipKind::Expose => (
            "Expose Relationship",
            "expose",
            "Dashed dependency with open arrowhead indicating elements exposed into a view",
        ),
        RelationshipKind::Membership => (
            "Owned Membership",
            "member",
            "Containment relationship with circle-plus marker on the owning namespace",
        ),
        RelationshipKind::ReferenceMembership => (
            "Reference Membership",
            "ref",
            "Non-composite (reference) membership with hollow diamond marker (Clause 7.6.1 Table 4)",
        ),
        RelationshipKind::Include => (
            "Include Use Case",
            "include",
            "Use case includes another use case in its behavior",
        ),
        RelationshipKind::Frame => (
            "Frame Concern",
            "frame",
            "Viewpoint or requirement frames a stakeholder concern",
        ),
        RelationshipKind::Causation => (
            "Causation Connection",
            "#causation",
            "Domain-library cause-effect connection linking cause occurrence(s) to effect(s)",
        ),
        RelationshipKind::Derivation => (
            "Requirement Derivation",
            "#derivation",
            "Domain-library derivation connection tracing derived requirement(s) from original",
        ),
        RelationshipKind::Refinement => (
            "Refinement Dependency",
            "#refinement",
            "Domain-library modeling metadata dependency refining an element or variant",
        ),
    }
}

pub(super) fn wrapped_label(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Wrap));
}

fn show_details_tab(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    external_libraries: &BTreeMap<String, String>,
    locale: Locale,
) -> Option<InspectorAction> {
    details_tab::show(
        ui,
        selected,
        draft,
        graph,
        active_layout,
        external_libraries,
        locale,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_lang::SysmlEngine;

    #[test]
    fn resolve_details_covers_every_sysml_element_type() {
        let mut files = BTreeMap::new();
        let src = r#"package Pkg {
    view Overview : GeneralView {
        expose Pkg::*;
    }
    port def PowerPort {
        in flowPower;
    }
    part def Wheel;
    part def Vehicle {
        part wheel : Wheel;
    }
    part rover : Vehicle;
    action Drive {
        action accel;
    }
    state Lifecycle {
        state Ready;
    }
    requirement <'REQ-1'> RangeReq {
        doc /* Vehicle range requirement */
    }
    use case DriveCase;
}
"#;
        files.insert("all.sysml".to_string(), src.to_string());
        let graph = SysmlEngine::parse_workspace(&files).graph;

        let check = |id: &str, expected_kind: &str, needle: &str| {
            let det = resolve_details(&graph, None, &ElementId::new(id), None)
                .unwrap_or_else(|| panic!("expected details for {id}"));
            assert_eq!(det.kind_label, expected_kind, "unexpected kind for {id}");
            let (s, e) = det
                .source_span
                .unwrap_or_else(|| panic!("expected source_span for {id}"));
            assert!(s < e && e <= src.len(), "invalid span ({s}..{e}) for {id}");
            assert!(
                src[s..e].contains(needle),
                "expected `{needle}` in `{}` for {id}",
                &src[s..e]
            );
            assert_eq!(
                element_source_span(&graph, &ElementId::new(id)),
                Some(("all.sysml".to_string(), s, e))
            );
        };

        check("Pkg", "Package", "package Pkg");
        check("Pkg::Overview", "General View", "view Overview");
        check("Pkg::PowerPort", "Port Definition", "port def PowerPort");
        check("Pkg::Wheel", "Part Definition", "part def Wheel");
        check("Pkg::Vehicle::wheel", "Part Usage", "part wheel : Wheel");
        check("Pkg::rover", "Part Usage", "part rover : Vehicle");
        check("Pkg::Drive", "Action", "action Drive");
        check("Pkg::Drive::accel", "Action", "action accel");
        check("Pkg::Lifecycle", "State Usage", "state Lifecycle");
        check("Pkg::Lifecycle::Ready", "State Usage", "state Ready");
        check("Pkg::RangeReq", "Requirement Usage", "RangeReq");
        check("Pkg::DriveCase", "UseCase", "use case DriveCase");
    }

    #[test]
    fn inspector_details_renders_all_target_kinds_in_dark_and_light_themes() {
        let mut files = BTreeMap::new();
        let src = r#"package Pkg {
    private import ScalarValues::*;
    port def PowerPort {
        out attribute current : Real;
    }
    part def BatteryPack {
        attribute capacityKWh : Real = 4.5;
        port powerOut : PowerPort;
    }
    part rover {
        part battery : BatteryPack;
    }
    view Overview : GeneralView {
        expose Pkg::*;
    }
}
"#;
        files.insert("test.sysml".to_string(), src.to_string());
        let graph = SysmlEngine::parse_workspace(&files).graph;
        assert!(
            !resolve_details(&graph, None, &ElementId::new("Pkg::BatteryPack"), None)
                .unwrap()
                .supports_value
        );
        assert!(
            resolve_details(&graph, None, &ElementId::new("Pkg::rover::battery"), None)
                .unwrap()
                .supports_value
        );

        let targets = [
            SelectedTarget::None,
            SelectedTarget::Element(ElementId::new("Pkg::BatteryPack")),
            SelectedTarget::Element(ElementId::new("Pkg::rover::battery")),
            SelectedTarget::Element(ElementId::new("Pkg::Overview")),
            SelectedTarget::Port {
                node_key: "Pkg::BatteryPack".to_string(),
                owner_label: "BatteryPack".to_string(),
                port_name: "powerOut".to_string(),
                port_type: Some("PowerPort".to_string()),
                direction: PortDirection::Out,
                is_conjugated: false,
                side: Some(PortSide::Right),
                file: "test.sysml".to_string(),
            },
            SelectedTarget::Edge {
                name: Some("powerBus".to_string()),
                source: "battery".to_string(),
                target: "motor".to_string(),
                source_port: Some("powerOut".to_string()),
                target_port: Some("powerIn".to_string()),
                kind: RelationshipKind::Connection,
                type_name: None,
                owner_scope: Some("Rover".to_string()),
                trigger: None,
                guard: None,
                effect: None,
                span: None,
                file: "test.sysml".to_string(),
            },
        ];

        let collab = ProjectCollab::default();
        let ext_libs = BTreeMap::new();
        let cached_syms = BTreeMap::new();
        let editor_settings = crate::app::EditorSettings::default();
        let mut llm = crate::llm::LlmAssistantState::default();
        let mut draft = InspectorDraft::default();
        let mut tab = InspectorTab::Details;

        for theme in [
            crate::ui::theme::ThemeMode::Dark,
            crate::ui::theme::ThemeMode::Light,
        ] {
            let ctx = egui::Context::default();
            crate::ui::theme::apply_theme(&ctx, theme);
            for target in &targets {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.allocate_ui(egui::vec2(340.0, 720.0), |ui| {
                        let _ = show_inspector_panel(
                            ui,
                            &mut tab,
                            &mut draft,
                            &mut llm,
                            &InspectorContext {
                                selected: target,
                                graph: &graph,
                                active_layout: None,
                                collab: &collab,
                                external_libraries: &ext_libs,
                                cached_lib_symbols: &cached_syms,
                                active_file: "test.sysml",
                                read_only_files: &BTreeSet::new(),
                                editor_settings: &editor_settings,
                                llm_context_badge: "test",
                                can_undo_ai: false,
                                locale: Locale::En,
                            },
                        );
                    });
                });
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn right_inspector_panel_width_stays_stable_across_frames_and_tabs() {
        let mut files = BTreeMap::new();
        let src = r#"package Pkg {
    part def BatteryPack {
        attribute veryLongAttributeNameThatShouldNeverPushPanelWidth : ScalarValues::Real = 4.5;
    }
}
"#;
        files.insert("test.sysml".to_string(), src.to_string());
        let graph = SysmlEngine::parse_workspace(&files).graph;
        let mut collab = ProjectCollab::default();
        let _ = collab.open_file("test.sysml", src);
        let ext_libs = BTreeMap::new();
        let cached_syms = BTreeMap::new();
        let editor_settings = crate::app::EditorSettings::default();
        let mut llm = crate::llm::LlmAssistantState::default();
        let mut draft = InspectorDraft::default();
        let target = SelectedTarget::Element(ElementId::new("Pkg::BatteryPack"));

        for tab_kind in [InspectorTab::Details, InspectorTab::Code, InspectorTab::Ai] {
            let mut tab = tab_kind;
            let ctx = egui::Context::default();
            let mut last_w = 0.0f32;
            for _frame in 0..10 {
                let raw_input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400.0, 900.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw_input, |ui| {
                    let resp = egui::Panel::right("syssur_right_inspector")
                        .resizable(true)
                        .default_size(340.0)
                        .size_range(240.0..=800.0)
                        .show(ui, |ui| {
                            let panel_rect = ui.max_rect();
                            ui.expand_to_include_rect(panel_rect);
                            let mut child_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(panel_rect)
                                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
                            );
                            child_ui.set_clip_rect(panel_rect.intersect(ui.clip_rect()));
                            let _ = show_inspector_panel(
                                &mut child_ui,
                                &mut tab,
                                &mut draft,
                                &mut llm,
                                &InspectorContext {
                                    selected: &target,
                                    graph: &graph,
                                    active_layout: None,
                                    collab: &collab,
                                    external_libraries: &ext_libs,
                                    cached_lib_symbols: &cached_syms,
                                    active_file: "test.sysml",
                                    read_only_files: &BTreeSet::new(),
                                    editor_settings: &editor_settings,
                                    llm_context_badge: "Active file: test.sysml",
                                    can_undo_ai: false,
                                    locale: Locale::En,
                                },
                            );
                        });
                    last_w = resp.response.rect.width();
                });
                out.textures_delta.clear();
            }
            assert!(
                (last_w - 340.0).abs() <= 1.0,
                "panel width drifted on tab {tab_kind:?}: got {last_w}"
            );
        }
    }
}
