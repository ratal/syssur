//! Right-side tabbed inspector panel (`[Details | .sysml Code]`).
//! Supports full OMG SysML v2 Clause 7 property editing, modifiers, visibility/direction,
//! Def<->Usage transformation, deletion, and live `.sysml` text editing.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_cmd::SyssurCommand;
use syssur_collab::ProjectCollab;
use syssur_lang::interchange::normative_library_uuid;
use syssur_lang::{parse_library_symbols, stdlib_source, LibraryCategory, LibrarySymbol};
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


mod details;
mod resolve;
mod view_editor;

use details::render_element_details;
pub(crate) use resolve::element_source_span;
use resolve::resolve_details;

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

pub(super) fn wrapped_label(ui: &mut Ui, text: impl Into<egui::WidgetText>) {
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
                            ui.label(RichText::new(tr(locale, TextKey::InspLibPackage)).weak());
                            wrapped_label(ui, package_name);
                            ui.end_row();
                            if let Some(s) = sym {
                                ui.label(RichText::new(tr(locale, TextKey::InspLibSymbol)).weak());
                                wrapped_label(ui, format!("{} {}", s.kind, s.name));
                                ui.end_row();
                            }
                            ui.label(
                                RichText::new(tr(locale, TextKey::FieldQualifiedName)).weak(),
                            );
                            wrapped_label(ui, &qn);
                            ui.end_row();
                            ui.label(RichText::new(tr(locale, TextKey::InspLibFile)).weak());
                            wrapped_label(ui, rel_path);
                            ui.end_row();
                            ui.label(RichText::new(tr(locale, TextKey::InspLibUuid)).weak());
                            ui.horizontal(|ui| {
                                wrapped_label(ui, RichText::new(&uuid_str).monospace().small());
                                if ui.small_button(tr(locale, TextKey::InspCopyId)).clicked() {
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
