//! Right-side tabbed inspector panel (`[Details | .sysml Code]`).
//! Supports full OMG SysML v2 Clause 7 property editing, modifiers, visibility/direction,
//! Def<->Usage transformation, deletion, and live `.sysml` text editing.

use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use crate::views::annotations_for_element;
use egui::{CornerRadius, RichText, ScrollArea, Stroke, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_cmd::SyssurCommand;
use syssur_collab::ProjectCollab;
use syssur_lang::interchange::normative_library_uuid;
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_lang::{parse_library_symbols, stdlib_source, LibraryCategory, LibrarySymbol};
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{
    ActionNode, ActionNodeKind, AttributeUsage, DefinitionGraph, DiagnosticFix, ElementId,
    ElementModifiers, FeatureOrigin, InstancePath, PortDirection, RelationshipKind, StateNode,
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
    EditFileText { file: String, text: String },
    ApplyDiagnosticFix(DiagnosticFix),
    JumpToSpan { file: String, start: usize, end: usize },
    FormatFile { file: String },
    SelectFile(String),
    JumpToCode(String),
    OpenCodeTab,
    OpenView(ElementId),
    Llm(crate::llm::LlmUiAction),
}

struct BlockPortSummary {
    name: String,
    type_name: Option<String>,
    is_conjugated: bool,
    direction: PortDirection,
    explicit_direction: Option<PortDirection>,
    decl_file: String,
    decl_owner: Option<String>,
}

struct BlockEditContext {
    owner_name: String,
    is_part_def: bool,
    specializes: String,
    attributes: Vec<(AttributeUsage, bool)>,
    ports: Vec<BlockPortSummary>,
    node_key: Option<String>,
}

struct ResolvedDetails {
    key: String,
    kind_label: String,
    kind_hint: Option<String>,
    qualified_name: String,
    short_name: String,
    source_file: String,
    source_span: Option<(usize, usize)>,
    origin_label: Option<String>,
    short_id: Option<String>,
    doc: Option<String>,
    type_name: Option<String>,
    multiplicity: Option<u32>,
    modifiers: ElementModifiers,
    supports_doc: bool,
    supports_short_id: bool,
    supports_type: bool,
    supports_def_usage: bool,
    supports_modifiers: bool,
    block_editor: Option<BlockEditContext>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_inspector_panel(
    ui: &mut Ui,
    tab: &mut InspectorTab,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    collab: &ProjectCollab,
    external_libraries: &BTreeMap<String, String>,
    cached_lib_symbols: &BTreeMap<String, Vec<LibrarySymbol>>,
    active_file: &str,
    editor_settings: &crate::app::EditorSettings,
    llm: &mut crate::llm::LlmAssistantState,
    llm_context_badge: &str,
    can_undo_ai: bool,
    locale: Locale,
) -> Option<InspectorAction> {
    ui.horizontal(|ui| {
        ui.selectable_value(tab, InspectorTab::Details, tr(locale, TextKey::TabDetails));
        ui.selectable_value(tab, InspectorTab::Code, tr(locale, TextKey::TabCodeEditor));
        ui.selectable_value(tab, InspectorTab::Ai, tr(locale, TextKey::TabAi));
    });
    ui.separator();

    match tab {
        InspectorTab::Details => {
            show_details_tab(ui, selected, draft, graph, active_layout, external_libraries, locale)
        }
        InspectorTab::Code => crate::ui::code_editor::show_code_tab(
            ui,
            selected,
            draft,
            graph,
            collab,
            external_libraries,
            cached_lib_symbols,
            active_file,
            editor_settings,
            locale,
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

fn wrapped_label(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Wrap));
}

#[allow(clippy::too_many_arguments)]
fn show_details_tab(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    external_libraries: &BTreeMap<String, String>,
    locale: Locale,
) -> Option<InspectorAction> {
    let mut action = None;
    let panel_w = ui.available_width().max(200.0);

    ScrollArea::both()
        .id_salt("inspector_details_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width((panel_w - 14.0).max(180.0));
            let value_col_w = (panel_w - 116.0).max(120.0);
            match selected {
                SelectedTarget::None => {
                    ui.add_space(12.0);
                    ui.scope(|ui| {
                        ui.set_max_width((panel_w - 16.0).max(160.0));
                        wrapped_label(ui, RichText::new(tr(locale, TextKey::DetailsSelectHint)).weak());
                    });
                }
                SelectedTarget::Edge {
                    name,
                    source,
                    target,
                    source_port,
                    target_port,
                    kind,
                    type_name,
                    owner_scope,
                    trigger,
                    guard,
                    effect,
                    span,
                    file,
                } => {
                    let key = format!(
                        "edge:{:?}:{source}->{target}:{kind:?}:{:?}:{:?}:{:?}:{:?}",
                        name, type_name, trigger, guard, effect
                    );
                    if draft.synced_key != key {
                        draft.synced_key = key;
                        draft.trigger = trigger.clone().unwrap_or_default();
                        draft.guard = guard.clone().unwrap_or_default();
                        draft.effect = effect.clone().unwrap_or_default();
                    }

                    let palette = ThemePalette::from_visuals(ui.visuals());
                    let (disp_name, sysml_kw, summary) = relationship_kind_info(*kind);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(disp_name).strong());
                        ui.label(
                            RichText::new(format!("[{sysml_kw}]"))
                                .color(palette.accent)
                                .monospace()
                                .small(),
                        );
                    });
                    ui.scope(|ui| {
                        ui.set_max_width((panel_w - 16.0).max(160.0));
                        wrapped_label(ui, RichText::new(summary).small().weak());
                    });
                    ui.separator();

                    egui::Grid::new("edge_details_grid")
                        .num_columns(2)
                        .max_col_width(value_col_w)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("{}:", tr(locale, TextKey::FieldType))).weak());
                            wrapped_label(ui, format!("{disp_name} ({sysml_kw})"));
                            ui.end_row();

                            if let Some(n) = name {
                                ui.label(RichText::new(format!("{}:", tr(locale, TextKey::FieldName))).weak());
                                wrapped_label(ui, n);
                                ui.end_row();
                            }
                            if let Some(tn) = type_name {
                                ui.label(RichText::new("Interface / Type:").weak());
                                wrapped_label(ui, tn);
                                ui.end_row();
                            }
                            if let Some(owner) = owner_scope {
                                ui.label(RichText::new("Owner:").weak());
                                wrapped_label(ui, owner);
                                ui.end_row();
                            }
                            ui.label(RichText::new("From:").weak());
                            wrapped_label(ui, source);
                            ui.end_row();
                            if let Some(sp) = source_port {
                                ui.label(RichText::new("Source Port:").weak());
                                wrapped_label(ui, sp);
                                ui.end_row();
                            }
                            ui.label(RichText::new("To:").weak());
                            wrapped_label(ui, target);
                            ui.end_row();
                            if let Some(tp) = target_port {
                                ui.label(RichText::new("Target Port:").weak());
                                wrapped_label(ui, tp);
                                ui.end_row();
                            }
                            ui.label(
                                RichText::new(format!("{}:", tr(locale, TextKey::FieldSourceFile)))
                                    .weak(),
                            );
                            wrapped_label(ui, file);
                            ui.end_row();
                        });

                    if *kind == RelationshipKind::Succession {
                        ui.separator();
                        ui.label(RichText::new(tr(locale, TextKey::FieldGuard)).strong());
                        ui.add(
                            TextEdit::singleline(&mut draft.guard)
                                .desired_width((panel_w - 18.0).max(120.0)),
                        );
                        ui.horizontal(|ui| {
                            if ui.button(tr(locale, TextKey::Apply)).clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::UpdateSuccessionGuard {
                                        file: file.clone(),
                                        source: source.clone(),
                                        target: target.clone(),
                                        new_guard: draft.guard.clone(),
                                    },
                                ));
                            }
                            if ui.button(tr(locale, TextKey::ClearGuard)).clicked() {
                                draft.guard.clear();
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::UpdateSuccessionGuard {
                                        file: file.clone(),
                                        source: source.clone(),
                                        target: target.clone(),
                                        new_guard: String::new(),
                                    },
                                ));
                            }
                        });
                    } else if *kind == RelationshipKind::Transition {
                        ui.separator();
                        ui.label(RichText::new("Trigger (accept)").strong());
                        ui.add(
                            TextEdit::singleline(&mut draft.trigger)
                                .desired_width((panel_w - 18.0).max(120.0)),
                        );
                        ui.label(RichText::new(tr(locale, TextKey::FieldGuard)).strong());
                        ui.add(
                            TextEdit::singleline(&mut draft.guard)
                                .desired_width((panel_w - 18.0).max(120.0)),
                        );
                        ui.label(RichText::new("Effect (do)").strong());
                        ui.add(
                            TextEdit::singleline(&mut draft.effect)
                                .desired_width((panel_w - 18.0).max(120.0)),
                        );
                        if ui.button(tr(locale, TextKey::Apply)).clicked() {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::UpdateTransition {
                                    file: file.clone(),
                                    source: source.clone(),
                                    target: target.clone(),
                                    trigger: draft.trigger.clone(),
                                    guard: draft.guard.clone(),
                                    effect: draft.effect.clone(),
                                },
                            ));
                        }
                    }

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::OpenInCode)).clicked() {
                            action = Some(match span {
                                Some(sp) if !sp.file.is_empty() => InspectorAction::JumpToSpan {
                                    file: sp.file.clone(),
                                    start: sp.start,
                                    end: sp.end,
                                },
                                _ => InspectorAction::JumpToCode(file.clone()),
                            });
                        }
                        if let Some(sp) = span {
                            let palette = ThemePalette::from_visuals(ui.visuals());
                            if ui
                                .button(
                                    RichText::new(tr(locale, TextKey::CanvasEdgeDelete))
                                        .color(palette.danger),
                                )
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteSpan {
                                        file: file.clone(),
                                        start: sp.start,
                                        end: sp.end,
                                        label: format!("{disp_name} {source} -> {target}"),
                                    },
                                ));
                            }
                        }
                    });
                }
                SelectedTarget::Port {
                    node_key,
                    owner_label,
                    port_name,
                    port_type,
                    direction,
                    is_conjugated,
                    side,
                    file,
                } => {
                    let live_port = active_layout
                        .and_then(|l| l.nodes.get(node_key))
                        .and_then(|n| n.ports.iter().find(|p| p.name == *port_name));
                    let live_usage =
                        crate::views::resolve_port_usage(graph, node_key, None, port_name);
                    let eff_conj = live_usage
                        .as_ref()
                        .map_or_else(|| live_port.map_or(*is_conjugated, |p| p.is_conjugated), |(u, _)| u.is_conjugated);
                    let explicit_dir = live_usage.as_ref().and_then(|(u, _)| u.explicit_direction);
                    let eff_base_dir = live_port.map_or(*direction, |p| p.direction);
                    let eff_type = live_port
                        .and_then(|p| p.type_label.clone())
                        .or_else(|| {
                            live_usage
                                .as_ref()
                                .and_then(|(u, _)| u.port_def.as_ref().map(|d| d.short_name().to_string()))
                        })
                        .or_else(|| port_type.clone());
                    let eff_side = live_port.map(|p| p.side).or(*side);
                    let eff_dir = live_usage
                        .as_ref()
                        .map(|(u, _)| u.direction)
                        .unwrap_or_else(|| eff_base_dir.effective_direction(eff_conj));
                    let decl_file = live_usage
                        .as_ref()
                        .map(|(u, _)| u.span.file.as_str())
                        .filter(|f| !f.is_empty())
                        .unwrap_or(file.as_str())
                        .to_string();
                    let decl_span = live_usage
                        .as_ref()
                        .filter(|(u, _)| !u.span.file.is_empty() || u.span.end > u.span.start)
                        .map(|(u, _)| (u.span.start, u.span.end));
                    let decl_owner = live_usage.as_ref().and_then(|(_, o)| o.clone());

                    let key = format!(
                        "port:{node_key}:{port_name}:{eff_conj}:{:?}:{:?}:{:?}:{:?}",
                        eff_type, eff_dir, explicit_dir, eff_side
                    );
                    if draft.synced_key != key {
                        draft.synced_key = key;
                        draft.name = port_name.clone();
                    }

                    let palette = ThemePalette::from_visuals(ui.visuals());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr(locale, TextKey::InspPortUsage)).strong());
                        ui.label(
                            RichText::new(if eff_conj { "[~port]" } else { "[port]" })
                                .color(if eff_conj {
                                    palette.port_conjugated
                                } else {
                                    palette.port_normal
                                })
                                .monospace()
                                .small(),
                        );
                    });
                    ui.separator();

                    egui::Grid::new("port_details_grid")
                        .num_columns(2)
                        .max_col_width(value_col_w)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new(format!("{}:", tr(locale, TextKey::FieldName))).weak());
                            wrapped_label(ui, port_name);
                            ui.end_row();

                            ui.label(RichText::new(tr(locale, TextKey::InspOwner)).weak());
                            wrapped_label(ui, owner_label);
                            ui.end_row();

                            if let Some(ref pt) = eff_type {
                                ui.label(RichText::new(tr(locale, TextKey::InspPortDef)).weak());
                                wrapped_label(
                                    ui,
                                    if eff_conj {
                                        format!("~{pt}")
                                    } else {
                                        pt.clone()
                                    },
                                );
                                ui.end_row();
                            }

                            ui.label(RichText::new(tr(locale, TextKey::InspDeclaredDir)).weak());
                            let declared_label = match explicit_dir {
                                Some(d) => format!("{d:?}"),
                                None if eff_type.is_some() => {
                                    format!("{eff_base_dir:?} (PortDef)")
                                }
                                None => "InOut".to_string(),
                            };
                            wrapped_label(ui, declared_label);
                            ui.end_row();

                            ui.label(RichText::new(tr(locale, TextKey::InspEffectiveDir)).weak());
                            wrapped_label(
                                ui,
                                format!(
                                    "{eff_dir:?}{}",
                                    if eff_conj { " (~)" } else { "" }
                                ),
                            );
                            ui.end_row();

                            if let Some(s) = eff_side {
                                ui.label(RichText::new(tr(locale, TextKey::InspBorderSide)).weak());
                                wrapped_label(ui, format!("{s:?}"));
                                ui.end_row();
                            }

                            ui.label(
                                RichText::new(format!("{}:", tr(locale, TextKey::FieldSourceFile)))
                                    .weak(),
                            );
                            wrapped_label(ui, &decl_file);
                            ui.end_row();
                        });

                    ui.separator();
                    ui.label(RichText::new(tr(locale, TextKey::FieldName)).strong());
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            TextEdit::singleline(&mut draft.name)
                                .desired_width((panel_w - 86.0).max(80.0)),
                        );
                        let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                            || resp.lost_focus();
                        if commit
                            && !draft.name.trim().is_empty()
                            && draft.name.trim() != port_name
                        {
                            action =
                                Some(InspectorAction::ApplyCommand(SyssurCommand::RenameElement {
                                    file: decl_file.clone(),
                                    old_name: port_name.clone(),
                                    new_name: draft.name.trim().to_string(),
                                }));
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(tr(locale, TextKey::InspDirection));
                        for (lbl, dir) in [
                            ("in", PortDirection::In),
                            ("out", PortDirection::Out),
                            ("inout", PortDirection::InOut),
                        ] {
                            if ui.selectable_label(eff_dir == dir, lbl).clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::SetDirection {
                                        file: decl_file.clone(),
                                        owner_name: decl_owner.clone(),
                                        element_name: port_name.clone(),
                                        direction: Some(lbl.to_string()),
                                    },
                                ));
                            }
                        }
                        if explicit_dir.is_some() && eff_type.is_some() {
                            if ui
                                .small_button(tr(locale, TextKey::CanvasPortInherit))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::SetDirection {
                                        file: decl_file.clone(),
                                        owner_name: decl_owner.clone(),
                                        element_name: port_name.clone(),
                                        direction: None,
                                    },
                                ));
                            }
                        }
                    });

                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::CanvasPortWire)).clicked() {
                            action = Some(InspectorAction::ArmPortWire {
                                node_key: node_key.clone(),
                                port_name: port_name.clone(),
                            });
                        }
                        if ui.button(tr(locale, TextKey::CanvasPortToggleConj)).clicked() {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::TogglePortConjugation {
                                    file: decl_file.clone(),
                                    owner_name: decl_owner.clone(),
                                    port_name: port_name.clone(),
                                },
                            ));
                        }
                    });

                    ui.add_space(4.0);
                    ui.label(RichText::new(tr(locale, TextKey::InspBorderSide)).weak().small());
                    ui.horizontal_wrapped(|ui| {
                        let cur_offset = live_port.map_or(0.5, |p| p.offset);
                        for (lbl, target_side) in [
                            ("T", Some(PortSide::Top)),
                            ("R", Some(PortSide::Right)),
                            ("B", Some(PortSide::Bottom)),
                            ("L", Some(PortSide::Left)),
                            ("Auto", None),
                        ] {
                            let is_cur = match target_side {
                                Some(s) => eff_side == Some(s),
                                None => false,
                            };
                            if ui.selectable_label(is_cur, lbl).clicked() {
                                action = Some(InspectorAction::MovePort {
                                    node_key: node_key.clone(),
                                    port_name: port_name.clone(),
                                    placement: target_side.map(|side| PortPlacement {
                                        side,
                                        offset: cur_offset,
                                    }),
                                });
                            }
                        }
                    });

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::OpenInCode)).clicked() {
                            action = Some(match decl_span {
                                Some((start, end)) if end > start => InspectorAction::JumpToSpan {
                                    file: decl_file.clone(),
                                    start,
                                    end,
                                },
                                _ => InspectorAction::JumpToCode(decl_file.clone()),
                            });
                        }
                        if ui
                            .button(
                                RichText::new(tr(locale, TextKey::CanvasPortDelete))
                                    .color(palette.danger),
                            )
                            .clicked()
                        {
                            action =
                                Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteElement {
                                    file: decl_file.clone(),
                                    kind_hint: Some("port".to_string()),
                                    name: port_name.clone(),
                                }));
                        }
                    });
                }
                SelectedTarget::Node { path, element_id } => {
                    let resolved = resolve_details(graph, active_layout, element_id, Some(path));
                    action = render_element_details(
                        ui,
                        resolved,
                        draft,
                        graph,
                        active_layout,
                        panel_w,
                        locale,
                    );
                }
                SelectedTarget::Element(element_id) => {
                    let resolved = resolve_details(graph, active_layout, element_id, None);
                    action = render_element_details(
                        ui,
                        resolved,
                        draft,
                        graph,
                        active_layout,
                        panel_w,
                        locale,
                    );
                }
                SelectedTarget::LibraryItem {
                    rel_path,
                    package_name,
                    symbol_name,
                    category,
                } => {
                    let src_opt = stdlib_source(rel_path)
                        .map(|s| s.to_string())
                        .or_else(|| external_libraries.get(rel_path).cloned());
                    let is_kerml = category.is_kerml() || rel_path.ends_with(".kerml");
                    let symbols = src_opt
                        .as_deref()
                        .map(|src| parse_library_symbols(rel_path, src, *category))
                        .unwrap_or_default();
                    let sym = symbol_name.as_deref().and_then(|sn| {
                        symbols.iter().find(|s| s.name == sn)
                    }).or_else(|| symbols.first());

                    let qn = sym
                        .map(|s| s.qualified_name.clone())
                        .unwrap_or_else(|| package_name.clone());
                    let uuid_str = sym
                        .map(|s| s.normative_uuid.clone())
                        .unwrap_or_else(|| normative_library_uuid(&qn, is_kerml));

                    let palette = ThemePalette::from_visuals(ui.visuals());
                    ui.label(
                        RichText::new(category.label())
                            .strong()
                            .color(palette.info),
                    );
                    ui.separator();

                    egui::Grid::new("lib_item_grid")
                        .num_columns(2)
                        .max_col_width(value_col_w)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            ui.label(RichText::new("Package:").weak());
                            wrapped_label(ui, package_name);
                            ui.end_row();
                            if let Some(s) = sym {
                                ui.label(RichText::new("Symbol:").weak());
                                wrapped_label(ui, format!("{} {}", s.kind, s.name));
                                ui.end_row();
                            }
                            ui.label(RichText::new("Qualified Name:").weak());
                            wrapped_label(ui, &qn);
                            ui.end_row();
                            ui.label(RichText::new("Library File:").weak());
                            wrapped_label(ui, rel_path);
                            ui.end_row();
                            ui.label(RichText::new("Normative UUID:").weak());
                            ui.horizontal(|ui| {
                                wrapped_label(ui, RichText::new(&uuid_str).monospace().small());
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(uuid_str.clone());
                                }
                            });
                            ui.end_row();
                        });

                    if let Some(doc) = sym.and_then(|s| s.doc.as_deref()) {
                        ui.separator();
                        ui.label(RichText::new("Documentation").strong());
                        wrapped_label(ui, doc);
                    }

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if let Some(pkg) = graph.packages.values().next() {
                            if ui
                                .button(format!("Insert `private import {package_name}::*;`"))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::AddPackageImport {
                                        file: pkg.span.file.clone(),
                                        package_name: pkg.name.clone(),
                                        target: format!("{package_name}::*"),
                                        is_private: true,
                                    },
                                ));
                            }
                        }
                        if ui.button("Open Library Source").clicked() {
                            if let Some(s) = sym {
                                draft.code_editor.pending_jump =
                                    Some((rel_path.clone(), s.span_start, s.span_end));
                            } else if let Some(sn) = symbol_name {
                                draft.code_search = sn.clone();
                                draft.code_search_index = 0;
                                draft.code_search_scroll_pending = true;
                            }
                            action = Some(InspectorAction::OpenCodeTab);
                        }
                    });
                }
            }
        });

    action
}

fn render_element_details(
    ui: &mut Ui,
    resolved: Option<ResolvedDetails>,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    panel_w: f32,
    locale: Locale,
) -> Option<InspectorAction> {
    let Some(info) = resolved else {
        ui.scope(|ui| {
            ui.set_max_width((panel_w - 16.0).max(160.0));
            wrapped_label(ui, RichText::new(tr(locale, TextKey::DetailsSelectHint)).weak());
        });
        return None;
    };
    let mut action = None;

    if draft.synced_key != info.key {
        draft.synced_key = info.key.clone();
        draft.name = info.short_name.clone();
        draft.short_id = info.short_id.clone().unwrap_or_default();
        draft.doc = info.doc.clone().unwrap_or_default();
        draft.type_name = info.type_name.clone().unwrap_or_default();
        draft.multiplicity = info
            .multiplicity
            .map(|m| m.to_string())
            .unwrap_or_default();
        draft.value_expr = info.modifiers.value_expr.clone().unwrap_or_default();
        draft.attr_drafts.clear();
        if let Some(ref blk) = info.block_editor {
            draft.specializes = blk.specializes.clone();
            for (attr, _) in &blk.attributes {
                draft.attr_drafts.insert(
                    attr.name.clone(),
                    (
                        attr.name.clone(),
                        attr.type_name.clone().unwrap_or_default(),
                        attr.value_expr.clone().unwrap_or_default(),
                    ),
                );
            }
        } else {
            draft.specializes.clear();
        }
        if let Some(view) = graph.views.get(&ElementId::new(&info.qualified_name)) {
            draft.view_base = view
                .base_views
                .first()
                .map(|b| b.as_str().to_string())
                .unwrap_or_default();
            draft.view_rendering = view.rendering.clone().unwrap_or_default();
        } else {
            draft.view_base.clear();
            draft.view_rendering.clear();
        }
        draft.new_expose.clear();
        draft.new_filter.clear();
        draft.new_viewpoint.clear();
    }

    let palette = ThemePalette::from_visuals(ui.visuals());

    // Sticky Element Header Card
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&info.kind_label)
                        .small()
                        .strong()
                        .color(palette.accent),
                );
                if info.supports_def_usage {
                    if ui.small_button("Def <-> Usage").clicked() {
                        action =
                            Some(InspectorAction::ApplyCommand(SyssurCommand::ToggleDefUsage {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                            }));
                    }
                }
            });
            ui.label(
                RichText::new(&info.short_name)
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            wrapped_label(
                ui,
                RichText::new(&info.qualified_name)
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
            if let Some(ref origin) = info.origin_label {
                wrapped_label(ui, RichText::new(origin).small().weak());
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !info.source_file.is_empty()
                    && ui.small_button(tr(locale, TextKey::OpenInCode)).clicked()
                {
                    action = Some(match info.source_span {
                        Some((start, end)) => InspectorAction::JumpToSpan {
                            file: info.source_file.clone(),
                            start,
                            end,
                        },
                        None => InspectorAction::JumpToCode(info.source_file.clone()),
                    });
                }
                if ui.small_button(tr(locale, TextKey::InspCopyId)).clicked() {
                    ui.ctx().copy_text(info.qualified_name.clone());
                }
                if ui
                    .small_button(
                        RichText::new(tr(locale, TextKey::DeleteElement)).color(palette.danger),
                    )
                    .clicked()
                {
                    action = Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteElement {
                        file: info.source_file.clone(),
                        kind_hint: info.kind_hint.clone(),
                        name: info.short_name.clone(),
                    }));
                }
            });
        });
    ui.add_space(6.0);

    // Name (auto-commit on Enter or focus lost when edited)
    ui.label(RichText::new(tr(locale, TextKey::FieldName)).strong());
    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(&mut draft.name)
                .desired_width((panel_w - 86.0).max(80.0)),
        );
        let commit = ui.button(tr(locale, TextKey::Apply)).clicked() || resp.lost_focus();
        if commit
            && !draft.name.trim().is_empty()
            && draft.name.trim() != info.short_name
        {
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::RenameElement {
                file: info.source_file.clone(),
                old_name: info.short_name.clone(),
                new_name: draft.name.trim().to_string(),
            }));
        }
    });

    // Short Name / ID
    if info.supports_short_id {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldShortId)).strong());
        ui.horizontal(|ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut draft.short_id)
                    .desired_width((panel_w - 86.0).max(80.0)),
            );
            let cur_sid = info.short_id.as_deref().unwrap_or("");
            let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                || (resp.lost_focus() && draft.short_id.trim() != cur_sid);
            if commit && draft.short_id.trim() != cur_sid {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::UpdateElementShortId {
                        file: info.source_file.clone(),
                        element_name: info.short_name.clone(),
                        new_short_id: draft.short_id.trim().to_string(),
                    },
                ));
            }
        });
    }

    // Type & Multiplicity
    if info.supports_type {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldType)).strong());
        let type_resp = ui.add(
            TextEdit::singleline(&mut draft.type_name)
                .desired_width((panel_w - 18.0).max(120.0)),
        );
        ui.label(RichText::new(tr(locale, TextKey::FieldMultiplicity)).strong());
        ui.horizontal(|ui| {
            let mult_resp = ui.add(TextEdit::singleline(&mut draft.multiplicity).desired_width(72.0));
            let cur_type = info.type_name.as_deref().unwrap_or("");
            let cur_mult = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
            let changed = draft.type_name.trim() != cur_type || draft.multiplicity.trim() != cur_mult;
            let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                || ((type_resp.lost_focus() || mult_resp.lost_focus()) && changed);
            if commit && changed {
                let mult = draft.multiplicity.trim().parse::<u32>().ok();
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::UpdatePartUsageType {
                        file: info.source_file.clone(),
                        part_name: info.short_name.clone(),
                        new_type: draft.type_name.trim().to_string(),
                        multiplicity: mult,
                    },
                ));
            }
        });
    }

    // Feature Value (= expr)
    if info.supports_modifiers {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::InspValueExpr)).strong());
        ui.horizontal(|ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut draft.value_expr)
                    .desired_width((panel_w - 86.0).max(80.0)),
            );
            let cur_val = info.modifiers.value_expr.as_deref().unwrap_or("");
            let changed = draft.value_expr != cur_val;
            let commit =
                ui.button(tr(locale, TextKey::Apply)).clicked() || (resp.lost_focus() && changed);
            if commit && changed {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::SetFeatureValue {
                        file: info.source_file.clone(),
                        element_name: info.short_name.clone(),
                        value_expr: draft.value_expr.clone(),
                    },
                ));
            }
        });
        if let Some(si_hint) = parse_quantity_to_si_hint(&draft.value_expr) {
            ui.label(
                RichText::new(tr_args(
                    locale,
                    "insp-si-equivalent",
                    &[("si", si_hint.into())],
                ))
                .small()
                .color(palette.info),
            );
        }
    }

    // Clause 7 Modifiers, Visibility & Direction
    if info.supports_modifiers {
        ui.add_space(4.0);
        ui.collapsing(tr(locale, TextKey::InspModifiersSection), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::InspVisibility));
                let cur_vis = info.modifiers.visibility.as_deref().unwrap_or("default");
                for (key_lbl, vis_id, val) in [
                    (tr(locale, TextKey::InspDefault), "default", None),
                    ("public", "public", Some("public")),
                    ("private", "private", Some("private")),
                    ("protected", "protected", Some("protected")),
                ] {
                    if ui.selectable_label(cur_vis == vis_id, key_lbl).clicked() {
                        action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetVisibility {
                            file: info.source_file.clone(),
                            element_name: info.short_name.clone(),
                            visibility: val.map(str::to_string),
                        }));
                    }
                }
            });

            if !info
                .kind_hint
                .as_deref()
                .is_some_and(|k| k.ends_with(" def"))
            {
                ui.horizontal(|ui| {
                    ui.label(tr(locale, TextKey::InspDirection));
                    for (btn_lbl, kw, dir_opt) in [
                        (tr(locale, TextKey::InspNone), "none", None),
                        ("in", "in", Some(PortDirection::In)),
                        ("out", "out", Some(PortDirection::Out)),
                        ("inout", "inout", Some(PortDirection::InOut)),
                    ] {
                        if ui
                            .selectable_label(info.modifiers.direction == dir_opt, btn_lbl)
                            .clicked()
                        {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::SetDirection {
                                    file: info.source_file.clone(),
                                    owner_name: None,
                                    element_name: info.short_name.clone(),
                                    direction: dir_opt.map(|_| kw.to_string()),
                                },
                            ));
                        }
                    }
                });
            }

            ui.horizontal_wrapped(|ui| {
                for (kw, active) in [
                    ("abstract", info.modifiers.is_abstract),
                    ("variation", info.modifiers.is_variation),
                    ("variant", info.modifiers.is_variant),
                    ("individual", info.modifiers.is_individual),
                    ("ref", info.modifiers.is_ref),
                    ("derived", info.modifiers.is_derived),
                    ("constant", info.modifiers.is_constant),
                    ("parallel", info.modifiers.is_parallel),
                ] {
                    if ui.selectable_label(active, kw).clicked() {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::ToggleModifier {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                                modifier: kw.to_string(),
                            },
                        ));
                    }
                }
            });
        });
    }

    // Documentation / Requirement text
    if info.supports_doc {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldDoc)).strong());
        ui.add_sized(
            [(panel_w - 18.0).max(120.0), 82.0],
            TextEdit::multiline(&mut draft.doc),
        );
        if ui.button(tr(locale, TextKey::Apply)).clicked() {
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::UpdateElementDoc {
                    file: info.source_file.clone(),
                    element_name: info.short_name.clone(),
                    new_doc: draft.doc.clone(),
                },
            ));
        }
    }

    // Block Properties, Attributes, Specialization & Port Repositioning
    if let Some(ref blk) = info.block_editor {
        if blk.is_part_def {
            ui.add_space(4.0);
            ui.label(RichText::new(tr(locale, TextKey::InspSpecializes)).strong());
            ui.horizontal(|ui| {
                let resp = ui.add(
                    TextEdit::singleline(&mut draft.specializes)
                        .hint_text("BasePartDef")
                        .desired_width((panel_w - 86.0).max(80.0)),
                );
                let changed = draft.specializes != blk.specializes;
                let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                    || (resp.lost_focus() && changed);
                if commit && changed {
                    action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::UpdatePartDefSpecializes {
                            file: info.source_file.clone(),
                            def_name: blk.owner_name.clone(),
                            specializes: draft.specializes.clone(),
                        },
                    ));
                }
            });
        }

        ui.add_space(4.0);
        let attrs_heading = tr_args(
            locale,
            "insp-attributes-heading",
            &[("count", blk.attributes.len().into())],
        );
        egui::CollapsingHeader::new(attrs_heading)
            .default_open(true)
            .show(ui, |ui| {
                for (attr, is_inherited) in &blk.attributes {
                    let entry = draft
                        .attr_drafts
                        .entry(attr.name.clone())
                        .or_insert_with(|| {
                            (
                                attr.name.clone(),
                                attr.type_name.clone().unwrap_or_default(),
                                attr.value_expr.clone().unwrap_or_default(),
                            )
                        });
                    ui.push_id(&attr.name, |ui| {
                        ui.horizontal(|ui| {
                            if *is_inherited {
                                ui.label(RichText::new("^").small().color(palette.info));
                            }
                            ui.add(TextEdit::singleline(&mut entry.0).desired_width(72.0).hint_text("name"));
                            ui.label(":");
                            ui.add(TextEdit::singleline(&mut entry.1).desired_width(64.0).hint_text("Type"));
                            ui.label("=");
                            ui.add(TextEdit::singleline(&mut entry.2).desired_width(64.0).hint_text("val"));
                            if ui.small_button(tr(locale, TextKey::Apply)).clicked()
                                && !entry.0.trim().is_empty()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::UpdateAttribute {
                                        file: info.source_file.clone(),
                                        owner_name: blk.owner_name.clone(),
                                        old_name: attr.name.clone(),
                                        new_name: entry.0.trim().to_string(),
                                        type_name: (!entry.1.trim().is_empty())
                                            .then(|| entry.1.trim().to_string()),
                                        value_expr: (!entry.2.trim().is_empty())
                                            .then(|| entry.2.trim().to_string()),
                                    },
                                ));
                            }
                            if !*is_inherited
                                && ui
                                    .small_button(RichText::new("×").color(palette.danger))
                                    .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteAttribute {
                                        file: info.source_file.clone(),
                                        owner_name: blk.owner_name.clone(),
                                        attr_name: attr.name.clone(),
                                    },
                                ));
                            }
                        });
                        if let Some(si_hint) = parse_quantity_to_si_hint(&entry.2) {
                            ui.label(
                                RichText::new(format!("  SI: {si_hint}"))
                                    .small()
                                    .color(palette.info),
                            );
                        }
                    });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut draft.new_attr_name).desired_width(72.0).hint_text("newAttr"));
                    ui.add(TextEdit::singleline(&mut draft.new_attr_type).desired_width(64.0).hint_text("Real"));
                    ui.add(TextEdit::singleline(&mut draft.new_attr_value).desired_width(56.0).hint_text("0.0"));
                    if ui.small_button(tr(locale, TextKey::InspAdd)).clicked()
                        && !draft.new_attr_name.trim().is_empty()
                    {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::CreateAttribute {
                                file: info.source_file.clone(),
                                owner_name: blk.owner_name.clone(),
                                name: draft.new_attr_name.trim().to_string(),
                                type_name: (!draft.new_attr_type.trim().is_empty())
                                    .then(|| draft.new_attr_type.trim().to_string()),
                                value_expr: (!draft.new_attr_value.trim().is_empty())
                                    .then(|| draft.new_attr_value.trim().to_string()),
                            },
                        ));
                        draft.new_attr_name.clear();
                        draft.new_attr_type.clear();
                        draft.new_attr_value.clear();
                    }
                });
            });

        ui.add_space(4.0);
        let ports_heading = tr_args(
            locale,
            "insp-ports-heading",
            &[("count", blk.ports.len().into())],
        );
        egui::CollapsingHeader::new(ports_heading)
            .default_open(!blk.ports.is_empty())
            .show(ui, |ui| {
                let pnode = blk
                    .node_key
                    .as_ref()
                    .and_then(|k| active_layout.and_then(|l| l.nodes.get(k)));
                for port in &blk.ports {
                    let positioned = pnode.and_then(|pn| pn.ports.iter().find(|pp| pp.name == port.name));
                    let cur_side = positioned.map(|pp| pp.side).unwrap_or(PortSide::Right);
                    let cur_off = positioned.map(|pp| pp.offset).unwrap_or(0.5);

                    ui.push_id(&port.name, |ui| {
                        ui.horizontal(|ui| {
                            let title = match port.type_name.as_deref() {
                                Some(tn) if port.is_conjugated => format!("{} : ~{tn}", port.name),
                                Some(tn) => format!("{} : {tn}", port.name),
                                None => format!("{} ({:?})", port.name, port.direction),
                            };
                            ui.label(RichText::new(title).monospace());
                            for (lbl, dir) in [
                                ("in", PortDirection::In),
                                ("out", PortDirection::Out),
                                ("inout", PortDirection::InOut),
                            ] {
                                let active = port.direction == dir;
                                if ui.selectable_label(active, lbl).clicked() {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: port.decl_file.clone(),
                                            owner_name: port.decl_owner.clone(),
                                            element_name: port.name.clone(),
                                            direction: Some(lbl.to_string()),
                                        },
                                    ));
                                }
                            }
                            if port.explicit_direction.is_some() && port.type_name.is_some() {
                                if ui
                                    .small_button("↺")
                                    .on_hover_text(tr(locale, TextKey::CanvasPortInherit))
                                    .clicked()
                                {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: port.decl_file.clone(),
                                            owner_name: port.decl_owner.clone(),
                                            element_name: port.name.clone(),
                                            direction: None,
                                        },
                                    ));
                                }
                            }
                            if ui
                                .small_button("~")
                                .on_hover_text(tr(locale, TextKey::CanvasPortToggleConj))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::TogglePortConjugation {
                                        file: port.decl_file.clone(),
                                        owner_name: port.decl_owner.clone(),
                                        port_name: port.name.clone(),
                                    },
                                ));
                            }
                            if ui
                                .small_button(RichText::new("×").color(palette.danger))
                                .on_hover_text(tr(locale, TextKey::CanvasPortDelete))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteElement {
                                        file: info.source_file.clone(),
                                        kind_hint: Some("port".to_string()),
                                        name: port.name.clone(),
                                    },
                                ));
                            }
                        });

                        if let Some(ref nk) = blk.node_key {
                            ui.horizontal(|ui| {
                                for (lbl, side) in [
                                    ("T", PortSide::Top),
                                    ("R", PortSide::Right),
                                    ("B", PortSide::Bottom),
                                    ("L", PortSide::Left),
                                ] {
                                    if ui.selectable_label(cur_side == side, lbl).clicked() {
                                        action = Some(InspectorAction::MovePort {
                                            node_key: nk.clone(),
                                            port_name: port.name.clone(),
                                            placement: Some(PortPlacement {
                                                side,
                                                offset: cur_off,
                                            }),
                                        });
                                    }
                                }
                                if ui.small_button("Auto").clicked() {
                                    action = Some(InspectorAction::MovePort {
                                        node_key: nk.clone(),
                                        port_name: port.name.clone(),
                                        placement: None,
                                    });
                                }
                            });
                        }
                    });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut draft.new_port_name).desired_width(72.0).hint_text("portName"));
                    ui.add(TextEdit::singleline(&mut draft.new_port_type).desired_width(68.0).hint_text("PortDef"));
                    ui.checkbox(&mut draft.new_port_conjugated, "~");
                    if ui.small_button(tr(locale, TextKey::InspAdd)).clicked()
                        && !draft.new_port_name.trim().is_empty()
                    {
                        let pdef = if draft.new_port_type.trim().is_empty() {
                            "Port".to_string()
                        } else {
                            draft.new_port_type.trim().to_string()
                        };
                        action = Some(InspectorAction::ApplyCommand(SyssurCommand::CreatePort {
                            file: info.source_file.clone(),
                            owner_def: blk.owner_name.clone(),
                            name: draft.new_port_name.trim().to_string(),
                            port_def: pdef,
                            conjugated: draft.new_port_conjugated,
                        }));
                        draft.new_port_name.clear();
                    }
                });
            });
    }

    // Chapter 9 Model Library Metadata, Package Library Status, Geometry & Trade Study Info
    let elem_id = ElementId::new(&info.qualified_name);
    if let Some(pkg) = graph.packages.get(&elem_id) {
        ui.separator();
        ui.label(
            RichText::new(format!("{} {}", pkg.stereotype(), pkg.name))
                .strong()
                .color(palette.info),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(pkg.is_library, "library")
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::ToggleModifier {
                        file: info.source_file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "library".to_string(),
                    },
                ));
            }
            if ui
                .selectable_label(pkg.is_standard, "standard")
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::ToggleModifier {
                        file: info.source_file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "standard".to_string(),
                    },
                ));
            }
        });
        if !pkg.filtered_members.is_empty() {
            egui::CollapsingHeader::new(format!(
                "Filtered Members ({})",
                pkg.filtered_members.len()
            ))
            .default_open(true)
            .show(ui, |ui| {
                for mid in &pkg.filtered_members {
                    wrapped_label(ui, format!("  • {mid}"));
                }
            });
        }
    }

    if let Some(view) = graph.views.get(&elem_id) {
        if let Some(view_act) = render_view_editor(ui, view, draft, graph, &palette) {
            action = Some(view_act);
        }
    }

    if let Some(st) = graph.resolve_state(&elem_id) {
        if st.is_parallel
            || st.entry_action.is_some()
            || st.do_action.is_some()
            || st.exit_action.is_some()
        {
            ui.separator();
            if st.is_parallel {
                ui.label(
                    RichText::new("parallel state")
                        .strong()
                        .color(palette.accent),
                );
            }
            if let Some(ref e) = st.entry_action {
                wrapped_label(ui, format!("entry / {e}"));
            }
            if let Some(ref d) = st.do_action {
                wrapped_label(ui, format!("do / {d}"));
            }
            if let Some(ref x) = st.exit_action {
                wrapped_label(ui, format!("exit / {x}"));
            }
        }
    }

    if let Some(act) = graph.resolve_action(&elem_id) {
        if act.detail.is_some() || act.return_param.is_some() {
            ui.separator();
            if let Some(ref d) = act.detail {
                wrapped_label(ui, format!("do: {d}"));
            }
            if let Some(ref r) = act.return_param {
                wrapped_label(ui, format!("return: {r}"));
            }
        }
    }

    if let Some(req) = graph.resolve_requirement(&elem_id) {
        if !req.assume_constraints.is_empty()
            || !req.require_constraints.is_empty()
            || !req.actors.is_empty()
            || !req.stakeholders.is_empty()
            || !req.framed_concerns.is_empty()
        {
            ui.separator();
            for a in &req.actors {
                wrapped_label(ui, format!("actor {a}"));
            }
            for s in &req.stakeholders {
                wrapped_label(ui, format!("stakeholder {s}"));
            }
            for c in &req.assume_constraints {
                wrapped_label(ui, c.clone());
            }
            for c in &req.require_constraints {
                wrapped_label(ui, c.clone());
            }
            for fc in &req.framed_concerns {
                wrapped_label(ui, format!("frame {}", fc.short_name()));
            }
        }
    }

    if let Some(pd) = graph.resolve_part_def(&elem_id) {
        if !pd.owned_features.is_empty() {
            ui.separator();
            let heading = tr_args(
                locale,
                "insp-owned-features",
                &[("count", pd.owned_features.len().into())],
            );
            egui::CollapsingHeader::new(heading)
                .default_open(true)
                .show(ui, |ui| {
                    for feat in &pd.owned_features {
                        wrapped_label(ui, format!("  • {feat}"));
                    }
                });
        }
    }

    if let Some(pdef) = graph.resolve_port_def(&elem_id) {
        if !pdef.features.is_empty() {
            ui.separator();
            let heading = tr_args(
                locale,
                "insp-port-features",
                &[("count", pdef.features.len().into())],
            );
            egui::CollapsingHeader::new(heading)
                .default_open(true)
                .show(ui, |ui| {
                    for feat in &pdef.features {
                        wrapped_label(ui, format!("  • {feat}"));
                    }
                });
        }
    }

    if let Some(elem) = graph.generic_elements.get(&elem_id) {
        if !elem.members.is_empty() || elem.result_expr.is_some() {
            ui.separator();
            for m in &elem.members {
                wrapped_label(ui, format!("  • {m}"));
            }
            if let Some(ref res) = elem.result_expr {
                wrapped_label(
                    ui,
                    tr_args(locale, "insp-result", &[("value", res.as_str().into())]),
                );
            }
        }
        if !elem.annotated_elements.is_empty() {
            ui.separator();
            let targets: Vec<_> = elem
                .annotated_elements
                .iter()
                .map(|t| t.as_str())
                .collect();
            let joined = targets.join(", ");
            wrapped_label(
                ui,
                tr_args(locale, "insp-about", &[("value", joined.as_str().into())]),
            );
        }
        if let Some(sm) = graph.semantic_metadata_defs.get(&elem_id) {
            if sm.base_type.is_some() || !sm.annotated_element_types.is_empty() {
                ui.separator();
                if let Some(ref bt) = sm.base_type {
                    wrapped_label(ui, format!("SemanticMetadata baseType: {bt}"));
                }
                if !sm.annotated_element_types.is_empty() {
                    wrapped_label(
                        ui,
                        format!("annotatedElement: {}", sm.annotated_element_types.join(", ")),
                    );
                }
            }
        }
        let keywords: Vec<&str> = if !elem.custom_keywords.is_empty() {
            elem.custom_keywords.iter().map(String::as_str).collect()
        } else if let Some(ref kw) = elem.custom_keyword {
            vec![kw.as_str()]
        } else {
            Vec::new()
        };
        if !keywords.is_empty() {
            ui.separator();
            let kw_line = keywords
                .iter()
                .map(|k| format!("#{k}"))
                .collect::<Vec<_>>()
                .join(" ");
            ui.label(
                RichText::new(tr_args(
                    locale,
                    "insp-user-keyword",
                    &[("value", kw_line.as_str().into())],
                ))
                .strong()
                .color(palette.accent),
            );
            for kw in keywords {
                if let Some(sm) = graph.semantic_metadata_defs.values().find(|d| {
                    d.name.eq_ignore_ascii_case(kw)
                        || d.short_name
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(kw))
                }) {
                    if let Some(ref bt) = sm.base_type {
                        wrapped_label(ui, format!("SemanticMetadata baseType (#{kw}): {bt}"));
                    }
                    if !sm.annotated_element_types.is_empty() {
                        wrapped_label(
                            ui,
                            format!(
                                "annotatedElement (#{kw}): {}",
                                sm.annotated_element_types.join(", ")
                            ),
                        );
                    }
                }
            }
        }
    }

    let anns = annotations_for_element(graph, &elem_id);
    if !anns.is_empty() {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-domain-metadata",
            &[("count", anns.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                for ann in anns {
                    let prefix_sym = if ann.is_prefix { "#" } else { "@" };
                    ui.label(
                        RichText::new(format!("{prefix_sym}{}", ann.metaclass))
                            .strong()
                            .color(palette.warning),
                    );
                    for (k, v) in &ann.properties {
                        wrapped_label(ui, format!("  {k} = {v}"));
                    }
                }
            });
    }

    let owned_geoms: Vec<_> = graph
        .geometry_items
        .values()
        .filter(|g| g.owner_id == elem_id || g.id == elem_id)
        .collect();
    if !owned_geoms.is_empty() {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-geometry-items",
            &[("count", owned_geoms.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                for g in owned_geoms {
                    ui.label(RichText::new(format!("{} ({:?})", g.name, g.shape_kind)).strong());
                    for (dk, dv) in &g.raw_dimensions {
                        let si = parse_quantity_to_si_hint(dv)
                            .map(|s| format!(" ({s})"))
                            .unwrap_or_default();
                        wrapped_label(ui, format!("  {dk} = {dv}{si}"));
                    }
                }
            });
    }

    if let Some(ts) = graph.trade_studies.get(&elem_id) {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-trade-studies",
            &[("count", ts.alternatives.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                if let Some(ref obj) = ts.objective {
                    wrapped_label(
                        ui,
                        tr_args(locale, "insp-objective", &[("value", obj.as_str().into())]),
                    );
                }
                for alt in &ts.alternatives {
                    ui.label(RichText::new(&alt.name).strong());
                    for (k, v) in &alt.attributes {
                        wrapped_label(ui, format!("  {k} = {v}"));
                    }
                }
            });
    }

    ui.separator();
    ui.scope(|ui| {
        ui.set_max_width((panel_w - 16.0).max(160.0));
        wrapped_label(
            ui,
            RichText::new(format!(
                "{}: {}",
                tr(locale, TextKey::FieldQualifiedName),
                info.qualified_name
            ))
            .small()
            .weak(),
        );
        if let Some(uuid_str) = graph.element_uuids.get(&elem_id) {
            ui.horizontal(|ui| {
                wrapped_label(
                    ui,
                    RichText::new(format!("UUID: {uuid_str}")).small().weak().monospace(),
                );
                if ui.small_button(tr(locale, TextKey::InspCopyId)).clicked() {
                    ui.ctx().copy_text(uuid_str.clone());
                }
            });
        }
        wrapped_label(
            ui,
            RichText::new(format!(
                "{}: {}",
                tr(locale, TextKey::FieldSourceFile),
                info.source_file
            ))
            .small()
            .weak(),
        );
    });
    ui.horizontal_wrapped(|ui| {
        if !info.source_file.is_empty() && ui.button(tr(locale, TextKey::OpenInCode)).clicked() {
            action = Some(match info.source_span {
                Some((start, end)) => InspectorAction::JumpToSpan {
                    file: info.source_file.clone(),
                    start,
                    end,
                },
                None => InspectorAction::JumpToCode(info.source_file.clone()),
            });
        }
        if ui
            .button(RichText::new(tr(locale, TextKey::DeleteElement)).color(palette.danger))
            .clicked()
        {
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteElement {
                file: info.source_file.clone(),
                kind_hint: info.kind_hint.clone(),
                name: info.short_name.clone(),
            }));
        }
    });

    action
}

fn resolve_details(
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    element_id: &ElementId,
    path: Option<&InstancePath>,
) -> Option<ResolvedDetails> {
    let short = element_id.short_name().to_string();
    let mods = graph
        .element_modifiers
        .get(element_id)
        .cloned()
        .unwrap_or_default();
    let resolved_node_key = path
        .map(InstancePath::canonical_key)
        .or_else(|| {
            active_layout.and_then(|layout| {
                layout
                    .nodes
                    .values()
                    .find(|n| n.path.leaf() == Some(element_id))
                    .map(|n| n.path.canonical_key())
            })
        });

    // Pass 1: exact ElementId matches across every collection (no short-name shadowing).
    if let Some(pkg) = graph.packages.get(element_id) {
        return Some(details_for_package(pkg, mods));
    }
    if let Some(view) = graph.views.get(element_id) {
        return Some(details_for_view(view, mods));
    }
    if let Some(pd) = graph.part_defs.get(element_id) {
        return Some(details_for_part_def(graph, pd, mods, resolved_node_key));
    }
    if let Some(pdef) = graph.port_defs.get(element_id) {
        return Some(details_for_port_def(pdef, mods));
    }
    if let Some(req) = graph.requirements.get(element_id) {
        return Some(details_for_requirement(req, graph, mods));
    }
    if let Some(st) = find_state_recursive(graph, element_id, true) {
        return Some(details_for_state(st, graph, mods));
    }
    if let Some(act) = crate::views::find_action_recursive(graph, element_id, true) {
        return Some(details_for_action(act, graph, mods));
    }
    if let Some(elem) = graph.generic_elements.get(element_id) {
        return Some(details_for_generic(elem, graph, mods));
    }
    if let Some(pu) = crate::views::find_part_usage(graph, element_id, true) {
        return Some(details_for_part_usage(
            graph,
            pu,
            path,
            mods,
            resolved_node_key,
        ));
    }

    // Pass 2: short-name fallback resolution when an unqualified ElementId was supplied.
    if let Some(pd) = graph.resolve_part_def(element_id) {
        return Some(details_for_part_def(graph, pd, mods, resolved_node_key));
    }
    if let Some(pu) = crate::views::find_part_usage(graph, element_id, false) {
        return Some(details_for_part_usage(
            graph,
            pu,
            path,
            mods,
            resolved_node_key,
        ));
    }
    if let Some(pdef) = graph.port_defs.values().find(|p| p.name == short) {
        return Some(details_for_port_def(pdef, mods));
    }
    if let Some(req) = graph.requirements.values().find(|r| r.name == short) {
        return Some(details_for_requirement(req, graph, mods));
    }
    if let Some(st) = find_state_recursive(graph, element_id, false) {
        return Some(details_for_state(st, graph, mods));
    }
    if let Some(act) = crate::views::find_action_recursive(graph, element_id, false) {
        return Some(details_for_action(act, graph, mods));
    }
    if let Some(elem) = graph.generic_elements.values().find(|e| e.name == short) {
        return Some(details_for_generic(elem, graph, mods));
    }
    if let Some(pkg) = graph.packages.values().find(|p| p.name == short) {
        return Some(details_for_package(pkg, mods));
    }
    if let Some(view) = graph.views.values().find(|v| v.name == short) {
        return Some(details_for_view(view, mods));
    }

    None
}

fn non_empty_span(sp: &syssur_model::Span) -> Option<(usize, usize)> {
    (!sp.file.is_empty()).then_some((sp.start, sp.end))
}

fn details_for_requirement(
    req: &syssur_model::RequirementNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("req:{}:{:?}:{:?}", req.id, req.short_id, req.doc),
        kind_label: if req.is_usage {
            "Requirement Usage".to_string()
        } else {
            "Requirement Definition".to_string()
        },
        kind_hint: Some(if req.is_usage { "requirement" } else { "requirement def" }.into()),
        qualified_name: req.id.as_str().to_string(),
        short_name: req.name.clone(),
        source_file: req.span.file.clone(),
        source_span: non_empty_span(&req.span),
        origin_label: None,
        short_id: req.short_id.clone(),
        doc: req.doc.clone(),
        type_name: req.type_def.as_ref().map(|d| d.short_name().to_string()),
        multiplicity: None,
        modifiers: graph
            .element_modifiers
            .get(&req.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: true,
        supports_short_id: true,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_state(
    st: &StateNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("state:{}:{:?}", st.id, st.doc),
        kind_label: if st.is_def {
            "State Definition".to_string()
        } else {
            "State Usage".to_string()
        },
        kind_hint: Some(if st.is_def { "state def" } else { "state" }.into()),
        qualified_name: st.id.as_str().to_string(),
        short_name: st.name.clone(),
        source_file: st.span.file.clone(),
        source_span: non_empty_span(&st.span),
        origin_label: None,
        short_id: None,
        doc: st.doc.clone(),
        type_name: None,
        multiplicity: None,
        modifiers: graph.element_modifiers.get(&st.id).cloned().unwrap_or(mods),
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_action(
    act: &ActionNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    let kind_label = match act.kind {
        ActionNodeKind::Action => {
            if act.is_def {
                "Action Definition"
            } else {
                "Action"
            }
        }
        ActionNodeKind::Perform => "Perform Action",
        ActionNodeKind::Accept => "Accept Action",
        ActionNodeKind::Send => "Send Action",
        ActionNodeKind::Assign => "Assignment Action",
        ActionNodeKind::If => "If Action",
        ActionNodeKind::WhileLoop => "While / Loop Action",
        ActionNodeKind::ForLoop => "For Loop Action",
        ActionNodeKind::Start => "Start Node",
        ActionNodeKind::Done => "Done Node",
        ActionNodeKind::Fork => "Fork Node",
        ActionNodeKind::Join => "Join Node",
        ActionNodeKind::Decide => "Decide Node",
        ActionNodeKind::Merge => "Merge Node",
        ActionNodeKind::Terminate => "Terminate Node",
    };
    ResolvedDetails {
        key: format!(
            "act:{}:{}:{:?}:{:?}",
            act.id, act.is_def, act.type_def, act.doc
        ),
        kind_label: kind_label.to_string(),
        kind_hint: None,
        qualified_name: act.id.as_str().to_string(),
        short_name: act.name.clone(),
        source_file: act.span.file.clone(),
        source_span: non_empty_span(&act.span),
        origin_label: None,
        short_id: None,
        doc: act.doc.clone(),
        type_name: act.type_def.as_ref().map(|t| t.as_str().to_string()),
        multiplicity: None,
        modifiers: graph
            .element_modifiers
            .get(&act.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: act.kind == ActionNodeKind::Action,
        supports_short_id: false,
        supports_type: act.kind == ActionNodeKind::Action && !act.is_def,
        supports_def_usage: act.kind == ActionNodeKind::Action,
        supports_modifiers: act.kind == ActionNodeKind::Action,
        block_editor: None,
    }
}

fn details_for_generic(
    elem: &syssur_model::SysmlElement,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("elem:{}:{:?}:{:?}", elem.id, elem.doc, elem.short_id),
        kind_label: if !elem.custom_keywords.is_empty() {
            let kws = elem
                .custom_keywords
                .iter()
                .map(|k| format!("#{k}"))
                .collect::<Vec<_>>()
                .join(" ");
            if elem.kind == syssur_model::SysmlElementKind::Metadata && elem.is_def {
                format!("{kws} Metadata Def")
            } else {
                format!("{kws}{}", if elem.is_def { " Def" } else { "" })
            }
        } else if let Some(ref kw) = elem.custom_keyword {
            format!("#{kw}{}", if elem.is_def { " Def" } else { "" })
        } else {
            format!(
                "{:?}{}",
                elem.kind,
                if elem.is_def { " Def" } else { "" }
            )
        },
        kind_hint: None,
        qualified_name: elem.id.as_str().to_string(),
        short_name: elem.name.clone(),
        source_file: elem.span.file.clone(),
        source_span: non_empty_span(&elem.span),
        origin_label: elem
            .type_ref
            .as_ref()
            .map(|t| format!(": {}", t.short_name())),
        short_id: elem.short_id.clone(),
        doc: elem.doc.clone(),
        type_name: elem.type_ref.as_ref().map(|t| t.short_name().to_string()),
        multiplicity: None,
        modifiers: graph
            .element_modifiers
            .get(&elem.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: true,
        supports_short_id: true,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_port_def(pdef: &syssur_model::PortDef, mods: ElementModifiers) -> ResolvedDetails {
    let dir_str = match pdef.direction {
        PortDirection::In => "in",
        PortDirection::Out => "out",
        PortDirection::InOut => "inout",
    };
    let origin_label = Some(match &pdef.item_type {
        Some(item) => format!("{dir_str} {item}"),
        None => dir_str.to_string(),
    });
    ResolvedDetails {
        key: format!("portdef:{}:{:?}:{:?}", pdef.id, pdef.direction, pdef.item_type),
        kind_label: "Port Definition".to_string(),
        kind_hint: Some("port def".into()),
        qualified_name: pdef.id.as_str().to_string(),
        short_name: pdef.name.clone(),
        source_file: pdef.span.file.clone(),
        source_span: non_empty_span(&pdef.span),
        origin_label,
        short_id: None,
        doc: None,
        type_name: pdef.item_type.clone(),
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_part_def(
    graph: &DefinitionGraph,
    pd: &syssur_model::PartDef,
    mods: ElementModifiers,
    resolved_node_key: Option<String>,
) -> ResolvedDetails {
    let eff_attrs: Vec<(AttributeUsage, bool)> = graph
        .effective_attributes_for_def(&pd.id)
        .into_iter()
        .map(|a| {
            let inherited = matches!(a.origin, FeatureOrigin::Inherited(_));
            (a, inherited)
        })
        .collect();
    let eff_ports: Vec<BlockPortSummary> = graph
        .effective_ports_for_def(&pd.id)
        .into_iter()
        .map(|p| BlockPortSummary {
            decl_file: if p.span.file.is_empty() {
                pd.span.file.clone()
            } else {
                p.span.file.clone()
            },
            decl_owner: crate::views::owner_short_from_port_id(&p.id)
                .or_else(|| Some(pd.name.clone())),
            name: p.name,
            type_name: p.port_def.as_ref().map(|d| d.short_name().to_string()),
            is_conjugated: p.is_conjugated,
            direction: p.direction,
            explicit_direction: p.explicit_direction,
        })
        .collect();
    let specializes_str = pd
        .specializes
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let attr_sig: Vec<String> = eff_attrs.iter().map(|(a, _)| a.display_label()).collect();
    let port_sig: Vec<String> = eff_ports
        .iter()
        .map(|p| {
            format!(
                "{}:{}:{:?}:{:?}",
                p.name, p.is_conjugated, p.direction, p.explicit_direction
            )
        })
        .collect();
    ResolvedDetails {
        key: format!(
            "partdef:{}:{}:{:?}:{:?}",
            pd.id, specializes_str, attr_sig, port_sig
        ),
        kind_label: "Part Definition".to_string(),
        kind_hint: Some("part def".into()),
        qualified_name: pd.id.as_str().to_string(),
        short_name: pd.name.clone(),
        source_file: pd.span.file.clone(),
        source_span: non_empty_span(&pd.span),
        origin_label: if pd.specializes.is_empty() {
            None
        } else {
            Some(format!(":> {specializes_str}"))
        },
        short_id: None,
        doc: None,
        type_name: None,
        multiplicity: None,
        modifiers: graph
            .element_modifiers
            .get(&pd.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: Some(BlockEditContext {
            owner_name: pd.name.clone(),
            is_part_def: true,
            specializes: specializes_str,
            attributes: eff_attrs,
            ports: eff_ports,
            node_key: resolved_node_key,
        }),
    }
}

fn details_for_part_usage(
    graph: &DefinitionGraph,
    pu: &syssur_model::PartUsage,
    path: Option<&InstancePath>,
    mods: ElementModifiers,
    resolved_node_key: Option<String>,
) -> ResolvedDetails {
    let origin_label = match &pu.origin {
        FeatureOrigin::Owned => None,
        FeatureOrigin::Inherited(b) => Some(format!("^ Inherited from {}", b.short_name())),
        FeatureOrigin::Subsetted(t) => Some(format!(":> Subsets {}", t.short_name())),
        FeatureOrigin::Redefined(t) => Some(format!(":>> Redefines {}", t.short_name())),
    };
    let mut by_attr: BTreeMap<String, (AttributeUsage, bool)> = BTreeMap::new();
    if let Some(ref td) = pu.type_def {
        for attr in graph.effective_attributes_for_def(td) {
            by_attr.insert(attr.name.clone(), (attr, true));
        }
    }
    for local in &pu.attributes {
        let mut merged = local.clone();
        if let Some((prev, _)) = by_attr.get(&merged.name) {
            if merged.type_name.is_none() {
                merged.type_name = prev.type_name.clone();
            }
            if merged.value_expr.is_none() {
                merged.value_expr = prev.value_expr.clone();
            }
        }
        by_attr.insert(merged.name.clone(), (merged, false));
    }
    let merged_attrs: Vec<(AttributeUsage, bool)> = by_attr.into_values().collect();
    let eff_ports_raw = if pu.ports.is_empty() {
        pu.type_def
            .as_ref()
            .map(|td| graph.effective_ports_for_def(td))
            .unwrap_or_default()
    } else {
        pu.ports.clone()
    };
    let eff_ports: Vec<BlockPortSummary> = eff_ports_raw
        .into_iter()
        .map(|p| BlockPortSummary {
            decl_file: if p.span.file.is_empty() {
                pu.span.file.clone()
            } else {
                p.span.file.clone()
            },
            decl_owner: crate::views::owner_short_from_port_id(&p.id)
                .or_else(|| Some(pu.name.clone())),
            name: p.name,
            type_name: p.port_def.as_ref().map(|d| d.short_name().to_string()),
            is_conjugated: p.is_conjugated,
            direction: p.direction,
            explicit_direction: p.explicit_direction,
        })
        .collect();
    let attr_sig: Vec<String> = merged_attrs
        .iter()
        .map(|(a, inh)| format!("{}({})", a.display_label(), inh))
        .collect();
    let port_sig: Vec<String> = eff_ports
        .iter()
        .map(|p| {
            format!(
                "{}:{}:{:?}:{:?}",
                p.name, p.is_conjugated, p.direction, p.explicit_direction
            )
        })
        .collect();
    ResolvedDetails {
        key: format!(
            "part:{}:{:?}:{:?}:{:?}:{:?}",
            pu.id,
            pu.type_def.as_ref().map(|t| t.as_str()),
            pu.multiplicity,
            attr_sig,
            port_sig
        ),
        kind_label: "Part Usage".to_string(),
        kind_hint: Some("part".into()),
        qualified_name: path
            .map(ToString::to_string)
            .unwrap_or_else(|| pu.id.as_str().to_string()),
        short_name: pu.name.clone(),
        source_file: pu.span.file.clone(),
        source_span: non_empty_span(&pu.span),
        origin_label,
        short_id: None,
        doc: None,
        type_name: pu.type_def.as_ref().map(|t| t.short_name().to_string()),
        multiplicity: pu.multiplicity,
        modifiers: graph
            .element_modifiers
            .get(&pu.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: true,
        supports_short_id: false,
        supports_type: true,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: Some(BlockEditContext {
            owner_name: pu.name.clone(),
            is_part_def: false,
            specializes: String::new(),
            attributes: merged_attrs,
            ports: eff_ports,
            node_key: resolved_node_key,
        }),
    }
}

fn details_for_package(pkg: &syssur_model::PackageNode, mods: ElementModifiers) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("pkg:{}", pkg.id),
        kind_label: "Package".to_string(),
        kind_hint: Some("package".into()),
        qualified_name: pkg.id.as_str().to_string(),
        short_name: pkg.name.clone(),
        source_file: pkg.span.file.clone(),
        source_span: non_empty_span(&pkg.span),
        origin_label: None,
        short_id: None,
        doc: None,
        type_name: None,
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_def_usage: false,
        supports_modifiers: false,
        block_editor: None,
    }
}

fn details_for_view(view: &syssur_model::ViewDef, mods: ElementModifiers) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("view:{}", view.id),
        kind_label: format!("{:?} View", view.kind),
        kind_hint: Some(if view.is_usage { "view" } else { "view def" }.into()),
        qualified_name: view.id.as_str().to_string(),
        short_name: view.name.clone(),
        source_file: view.span.file.clone(),
        source_span: non_empty_span(&view.span),
        origin_label: None,
        short_id: None,
        doc: view.doc.clone(),
        type_name: view
            .base_views
            .first()
            .map(|b| b.short_name().to_string()),
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn render_view_editor(
    ui: &mut Ui,
    view: &syssur_model::ViewDef,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    palette: &ThemePalette,
) -> Option<InspectorAction> {
    let mut action = None;
    let file = view.span.file.clone();
    let vname = view.name.clone();
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("View Specification (Table 24/25)")
                .strong()
                .color(palette.accent),
        );
        if ui.small_button("Open View Diagram").clicked() {
            action = Some(InspectorAction::OpenView(view.id.clone()));
        }
    });

    // Base view (: / :>)
    let rel_label = if view.is_usage {
        "Base View (:)"
    } else {
        "Super View (:>)"
    };
    ui.label(RichText::new(rel_label).small().weak());
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.view_base)
                .desired_width(135.0)
                .hint_text("e.g. GeneralView"),
        );
        egui::ComboBox::from_id_salt("view_base_preset")
            .selected_text("Presets")
            .width(72.0)
            .show_ui(ui, |ui| {
                for std_v in [
                    "GeneralView",
                    "InterconnectionView",
                    "ActionFlowView",
                    "StateTransitionView",
                    "SequenceView",
                    "BrowserView",
                    "GridView",
                    "GeometryView",
                ] {
                    if ui.selectable_label(draft.view_base == std_v, std_v).clicked() {
                        draft.view_base = std_v.to_string();
                    }
                }
                for cand in graph.views.values() {
                    if !cand.is_usage && cand.id != view.id {
                        let cstr = cand.name.as_str();
                        if ui
                            .selectable_label(draft.view_base == cstr, cstr)
                            .clicked()
                        {
                            draft.view_base = cstr.to_string();
                        }
                    }
                }
            });
        if ui.small_button("Set").clicked() {
            let trimmed = draft.view_base.trim().to_string();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetViewType {
                file: file.clone(),
                view_name: vname.clone(),
                is_def: !view.is_usage,
                base_view: (!trimmed.is_empty()).then_some(trimmed),
            }));
        }
        if !view.base_views.is_empty() && ui.small_button("Clear").clicked() {
            draft.view_base.clear();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetViewType {
                file: file.clone(),
                view_name: vname.clone(),
                is_def: !view.is_usage,
                base_view: None,
            }));
        }
    });

    // Rendering (render <target>;)
    ui.label(RichText::new("Rendering (render)").small().weak());
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.view_rendering)
                .desired_width(135.0)
                .hint_text("e.g. asElementDiagram"),
        );
        egui::ComboBox::from_id_salt("view_render_preset")
            .selected_text("Presets")
            .width(72.0)
            .show_ui(ui, |ui| {
                for std_r in [
                    "asElementDiagram",
                    "asTreeDiagram",
                    "asInterconnectionDiagram",
                    "asTextualNotation",
                    "asTableDiagram",
                ] {
                    if ui
                        .selectable_label(draft.view_rendering == std_r, std_r)
                        .clicked()
                    {
                        draft.view_rendering = std_r.to_string();
                    }
                }
                for g in graph.generic_elements.values() {
                    if g.kind == syssur_model::SysmlElementKind::Rendering && !g.is_def {
                        if ui
                            .selectable_label(draft.view_rendering == g.name, &g.name)
                            .clicked()
                        {
                            draft.view_rendering = g.name.clone();
                        }
                    }
                }
            });
        if ui.small_button("Set").clicked() {
            let trimmed = draft.view_rendering.trim().to_string();
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::SetViewRendering {
                    file: file.clone(),
                    view_name: vname.clone(),
                    rendering: (!trimmed.is_empty()).then_some(trimmed),
                },
            ));
        }
        if view.rendering.is_some() && ui.small_button("Clear").clicked() {
            draft.view_rendering.clear();
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::SetViewRendering {
                    file: file.clone(),
                    view_name: vname.clone(),
                    rendering: None,
                },
            ));
        }
    });

    // Exposes compartment
    ui.label(RichText::new("Exposes (expose)").small().weak());
    for pat in &view.expose_patterns {
        ui.horizontal(|ui| {
            ui.monospace(pat);
            if ui.small_button("x").on_hover_text("Remove expose").clicked() {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveExposeInView {
                        file: file.clone(),
                        view_name: vname.clone(),
                        target_pattern: pat.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_expose)
                .desired_width(145.0)
                .hint_text("Pkg::* or Pkg::Part"),
        );
        egui::ComboBox::from_id_salt("view_expose_pick")
            .selected_text("Pick")
            .width(56.0)
            .show_ui(ui, |ui| {
                for pkg_id in graph.packages.keys() {
                    let pat = format!("{}::*", pkg_id.as_str());
                    if ui.selectable_label(false, &pat).clicked() {
                        draft.new_expose = pat;
                    }
                }
                for pd_id in graph.part_defs.keys() {
                    let pat = pd_id.as_str().to_string();
                    if ui.selectable_label(false, &pat).clicked() {
                        draft.new_expose = pat;
                    }
                }
            });
        if ui.small_button("+ Expose").clicked() && !draft.new_expose.trim().is_empty() {
            let pat = draft.new_expose.trim().to_string();
            draft.new_expose.clear();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::ExposeInView {
                file: file.clone(),
                view_name: vname.clone(),
                target_pattern: pat,
            }));
        }
    });

    // Filters compartment
    ui.label(RichText::new("Filters (filter)").small().weak());
    let shown_filters = if !view.filter_expressions_raw.is_empty() {
        &view.filter_expressions_raw
    } else {
        &view.element_filters
    };
    for flt in shown_filters {
        ui.horizontal(|ui| {
            ui.monospace(flt);
            if ui.small_button("x").on_hover_text("Remove filter").clicked() {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveViewFilter {
                        file: file.clone(),
                        view_name: vname.clone(),
                        filter_expr: flt.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_filter)
                .desired_width(145.0)
                .hint_text("@SysML::PartUsage"),
        );
        egui::ComboBox::from_id_salt("view_filter_pick")
            .selected_text("Presets")
            .width(66.0)
            .show_ui(ui, |ui| {
                for preset in [
                    "@SysML::PartUsage",
                    "@SysML::PartDefinition",
                    "@SysML::PortUsage",
                    "@SysML::ActionUsage",
                    "@SysML::StateUsage",
                    "@SysML::RequirementUsage",
                    "@SysML::ViewpointUsage",
                    "@SysML::ViewUsage",
                ] {
                    if ui.selectable_label(false, preset).clicked() {
                        draft.new_filter = preset.to_string();
                    }
                }
            });
        if ui.small_button("+ Filter").clicked() && !draft.new_filter.trim().is_empty() {
            let flt = draft.new_filter.trim().to_string();
            draft.new_filter.clear();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::AddViewFilter {
                file: file.clone(),
                view_name: vname.clone(),
                filter_expr: flt,
            }));
        }
    });

    // Viewpoints compartment
    ui.label(RichText::new("Viewpoints (satisfy)").small().weak());
    for vp in &view.viewpoints {
        ui.horizontal(|ui| {
            ui.monospace(vp);
            if ui
                .small_button("x")
                .on_hover_text("Remove satisfy viewpoint")
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveViewSatisfyViewpoint {
                        file: file.clone(),
                        view_name: vname.clone(),
                        viewpoint: vp.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_viewpoint)
                .desired_width(145.0)
                .hint_text("Viewpoint name"),
        );
        egui::ComboBox::from_id_salt("view_vp_pick")
            .selected_text("Pick")
            .width(56.0)
            .show_ui(ui, |ui| {
                for g in graph.generic_elements.values() {
                    if g.kind == syssur_model::SysmlElementKind::Viewpoint && !g.is_def {
                        if ui.selectable_label(false, &g.name).clicked() {
                            draft.new_viewpoint = g.name.clone();
                        }
                    }
                }
            });
        if ui.small_button("+ Satisfy").clicked() && !draft.new_viewpoint.trim().is_empty() {
            let vp = draft.new_viewpoint.trim().to_string();
            draft.new_viewpoint.clear();
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::AddViewSatisfyViewpoint {
                    file: file.clone(),
                    view_name: vname.clone(),
                    viewpoint: vp,
                },
            ));
        }
    });

    if !view.child_views.is_empty() {
        wrapped_label(
            ui,
            format!(
                "Child Views: {}",
                view.child_views
                    .iter()
                    .map(|v| v.short_name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }

    action
}

fn find_state_recursive<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
    exact_only: bool,
) -> Option<&'a StateNode> {
    fn search<'a>(
        node: &'a StateNode,
        target: &ElementId,
        short: &str,
        exact_only: bool,
    ) -> Option<&'a StateNode> {
        if &node.id == target || (!exact_only && node.name == short) {
            return Some(node);
        }
        for child in &node.children {
            if let Some(found) = search(child, target, short, exact_only) {
                return Some(found);
            }
        }
        None
    }
    let short = target.short_name();
    graph
        .states
        .values()
        .find_map(|root| search(root, target, short, exact_only))
}

pub(crate) fn element_source_span(
    graph: &DefinitionGraph,
    element_id: &ElementId,
) -> Option<(String, usize, usize)> {
    let resolved = resolve_details(graph, None, element_id, None)?;
    let (start, end) = resolved.source_span?;
    Some((resolved.source_file, start, end))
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
}
