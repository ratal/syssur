//! Right-side tabbed inspector panel (`[Details | .sysml Code]`).
//! Supports full OMG SysML v2 Clause 7 property editing, modifiers, visibility/direction,
//! Def<->Usage transformation, deletion, and live `.sysml` text editing.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{header_icon_button, mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Margin, RichText, ScrollArea, Stroke, Ui};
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
    let mut action = None;
    let panel_w = ui.available_width().max(200.0);
    let palette = ThemePalette::from_visuals(ui.visuals());

    match selected {
        SelectedTarget::None => {
            ui.add_space(16.0);
            egui::Frame::NONE
                .fill(palette.elevated_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width((panel_w - 30.0).max(160.0));
                    ui.vertical_centered(|ui| {
                        let (irec, _) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                        crate::ui::icons::paint_icon(
                            ui.painter(),
                            irec,
                            UiIcon::Inspector,
                            palette.text_muted,
                        );
                        ui.add_space(6.0);
                        wrapped_label(
                            ui,
                            RichText::new(tr(locale, TextKey::DetailsSelectHint))
                                .color(palette.text_muted),
                        );
                        ui.add_space(6.0);
                        pill_badge(
                            ui,
                            "Ctrl+K",
                            palette.accent,
                            palette.accent_soft.gamma_multiply(0.5),
                        );
                    });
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

            let (disp_name, sysml_kw, summary) = relationship_kind_info(*kind);
            let badge_col = kind_badge_color(disp_name, Some(sysml_kw), &palette);

            // Pinned Edge Header Card
            egui::Frame::NONE
                .fill(palette.elevated_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width((panel_w - 22.0).max(160.0));
                    ui.horizontal(|ui| {
                        pill_badge(
                            ui,
                            &format!("{disp_name} [{sysml_kw}]"),
                            badge_col,
                            badge_col.gamma_multiply(0.16),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if let Some(sp) = span {
                                if header_icon_button(
                                    ui,
                                    UiIcon::Trash,
                                    Some(palette.danger),
                                    tr(locale, TextKey::CanvasEdgeDelete),
                                    &palette,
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
                            if header_icon_button(
                                ui,
                                UiIcon::Code,
                                None,
                                tr(locale, TextKey::OpenInCode),
                                &palette,
                            )
                            .clicked()
                            {
                                action = Some(match span {
                                    Some(sp) if !sp.file.is_empty() => {
                                        InspectorAction::JumpToSpan {
                                            file: sp.file.clone(),
                                            start: sp.start,
                                            end: sp.end,
                                        }
                                    }
                                    _ => InspectorAction::JumpToCode(file.clone()),
                                });
                            }
                        });
                    });
                    ui.add_space(3.0);
                    let heading = name
                        .as_deref()
                        .filter(|n| !n.is_empty())
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| format!("{source} -> {target}"));
                    ui.label(
                        RichText::new(heading)
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    wrapped_label(ui, RichText::new(summary).small().color(palette.text_muted));
                });
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("inspector_edge_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    section_card(
                        ui,
                        &palette,
                        tr(locale, TextKey::InspSectionIdentity),
                        None,
                        |_| {},
                        |ui| {
                            let from_str = match source_port {
                                Some(sp) => format!("{source}.{sp}"),
                                None => source.clone(),
                            };
                            let to_str = match target_port {
                                Some(tp) => format!("{target}.{tp}"),
                                None => target.clone(),
                            };
                            property_row(ui, 82.0, "From", &palette, |ui| {
                                wrapped_label(ui, RichText::new(&from_str).monospace().small());
                            });
                            property_row(ui, 82.0, "To", &palette, |ui| {
                                wrapped_label(ui, RichText::new(&to_str).monospace().small());
                            });
                            if let Some(tn) = type_name {
                                property_row(ui, 82.0, "Interface", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(tn).small());
                                });
                            }
                            if let Some(owner) = owner_scope {
                                property_row(ui, 82.0, "Owner", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(owner).small());
                                });
                            }
                            if !file.is_empty() {
                                property_row(
                                    ui,
                                    82.0,
                                    tr(locale, TextKey::FieldSourceFile),
                                    &palette,
                                    |ui| {
                                        wrapped_label(ui, RichText::new(file).small().weak());
                                    },
                                );
                            }
                        },
                    );

                    if *kind == RelationshipKind::Succession {
                        ui.add_space(6.0);
                        let cur_guard = guard.as_deref().unwrap_or("");
                        let clear_clicked = section_card(
                            ui,
                            &palette,
                            tr(locale, TextKey::FieldGuard),
                            None,
                            |ui| {
                                !cur_guard.is_empty()
                                    && mini_icon_button(
                                        ui,
                                        UiIcon::Trash,
                                        Some(palette.danger),
                                        tr(locale, TextKey::ClearGuard),
                                        &palette,
                                    )
                                    .clicked()
                            },
                            |ui| {
                                if let Some(new_g) = singleline_commit_field(
                                    ui,
                                    &mut draft.guard,
                                    cur_guard,
                                    "condition...",
                                    &palette,
                                ) {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::UpdateSuccessionGuard {
                                            file: file.clone(),
                                            source: source.clone(),
                                            target: target.clone(),
                                            new_guard: new_g,
                                        },
                                    ));
                                }
                            },
                        );
                        if clear_clicked {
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
                    } else if *kind == RelationshipKind::Transition {
                        ui.add_space(6.0);
                        let cur_t = trigger.as_deref().unwrap_or("");
                        let cur_g = guard.as_deref().unwrap_or("");
                        let cur_e = effect.as_deref().unwrap_or("");
                        section_card(
                            ui,
                            &palette,
                            "Transition",
                            None,
                            |_| {},
                            |ui| {
                                let mut committed = false;
                                property_row(ui, 82.0, "accept", &palette, |ui| {
                                    if singleline_commit_field(
                                        ui,
                                        &mut draft.trigger,
                                        cur_t,
                                        "signal / event",
                                        &palette,
                                    )
                                    .is_some()
                                    {
                                        committed = true;
                                    }
                                });
                                property_row(ui, 82.0, "if (guard)", &palette, |ui| {
                                    if singleline_commit_field(
                                        ui,
                                        &mut draft.guard,
                                        cur_g,
                                        "boolean expr",
                                        &palette,
                                    )
                                    .is_some()
                                    {
                                        committed = true;
                                    }
                                });
                                property_row(ui, 82.0, "do (effect)", &palette, |ui| {
                                    if singleline_commit_field(
                                        ui,
                                        &mut draft.effect,
                                        cur_e,
                                        "action",
                                        &palette,
                                    )
                                    .is_some()
                                    {
                                        committed = true;
                                    }
                                });
                                if committed {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::UpdateTransition {
                                            file: file.clone(),
                                            source: source.clone(),
                                            target: target.clone(),
                                            trigger: draft.trigger.trim().to_string(),
                                            guard: draft.guard.trim().to_string(),
                                            effect: draft.effect.trim().to_string(),
                                        },
                                    ));
                                }
                            },
                        );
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
            let live_usage = crate::views::resolve_port_usage(graph, node_key, None, port_name);
            let eff_conj = live_usage.as_ref().map_or_else(
                || live_port.map_or(*is_conjugated, |p| p.is_conjugated),
                |(u, _)| u.is_conjugated,
            );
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

            let port_col = if eff_conj {
                palette.port_conjugated
            } else {
                palette.port_normal
            };

            // Pinned Port Header Card
            egui::Frame::NONE
                .fill(palette.elevated_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width((panel_w - 22.0).max(160.0));
                    ui.horizontal(|ui| {
                        pill_badge(
                            ui,
                            if eff_conj { "~PORT" } else { "PORT" },
                            port_col,
                            port_col.gamma_multiply(0.16),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if header_icon_button(
                                ui,
                                UiIcon::Trash,
                                Some(palette.danger),
                                tr(locale, TextKey::CanvasPortDelete),
                                &palette,
                            )
                            .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteElement {
                                        file: decl_file.clone(),
                                        kind_hint: Some("port".to_string()),
                                        name: port_name.clone(),
                                    },
                                ));
                            }
                            if header_icon_button(
                                ui,
                                UiIcon::Code,
                                None,
                                tr(locale, TextKey::OpenInCode),
                                &palette,
                            )
                            .clicked()
                            {
                                action = Some(match decl_span {
                                    Some((start, end)) if end > start => {
                                        InspectorAction::JumpToSpan {
                                            file: decl_file.clone(),
                                            start,
                                            end,
                                        }
                                    }
                                    _ => InspectorAction::JumpToCode(decl_file.clone()),
                                });
                            }
                        });
                    });
                    ui.add_space(3.0);
                    let sig = match eff_type.as_deref() {
                        Some(pt) if eff_conj => format!("{port_name} : ~{pt}"),
                        Some(pt) => format!("{port_name} : {pt}"),
                        None => port_name.clone(),
                    };
                    ui.label(
                        RichText::new(sig)
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    wrapped_label(
                        ui,
                        RichText::new(format!("{owner_label} › {port_name}"))
                            .small()
                            .monospace()
                            .color(palette.text_muted),
                    );
                });
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("inspector_port_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    section_card(
                        ui,
                        &palette,
                        tr(locale, TextKey::InspSectionIdentity),
                        None,
                        |_| {},
                        |ui| {
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::FieldName),
                                &palette,
                                |ui| {
                                    if let Some(new_name) = singleline_commit_field(
                                        ui,
                                        &mut draft.name,
                                        port_name,
                                        "portName",
                                        &palette,
                                    ) {
                                        if !new_name.is_empty() && new_name != *port_name {
                                            action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::RenameElement {
                                                    file: decl_file.clone(),
                                                    old_name: port_name.clone(),
                                                    new_name,
                                                },
                                            ));
                                        }
                                    }
                                },
                            );
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspOwner),
                                &palette,
                                |ui| {
                                    wrapped_label(ui, RichText::new(owner_label).small());
                                },
                            );
                            if let Some(ref pt) = eff_type {
                                property_row(
                                    ui,
                                    82.0,
                                    tr(locale, TextKey::InspPortDef),
                                    &palette,
                                    |ui| {
                                        let label = if eff_conj {
                                            format!("~{pt}")
                                        } else {
                                            pt.clone()
                                        };
                                        wrapped_label(ui, RichText::new(label).monospace().small());
                                    },
                                );
                            }
                            let declared_label = match explicit_dir {
                                Some(d) => format!("{d:?}"),
                                None if eff_type.is_some() => format!("{eff_base_dir:?} (PortDef)"),
                                None => "InOut".to_string(),
                            };
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspDeclaredDir),
                                &palette,
                                |ui| {
                                    wrapped_label(ui, RichText::new(declared_label).small());
                                },
                            );
                        },
                    );
                    ui.add_space(6.0);

                    let wire_clicked = section_card(
                        ui,
                        &palette,
                        "Direction & Placement",
                        None,
                        |ui| {
                            ui.small_button(tr(locale, TextKey::CanvasPortWire))
                                .clicked()
                        },
                        |ui| {
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspEffectiveDir),
                                &palette,
                                |ui| {
                                    ui.horizontal(|ui| {
                                        let mut cur_dir = eff_dir;
                                        if let Some(d) = segmented_tabs(
                                            ui,
                                            &mut cur_dir,
                                            &[
                                                (PortDirection::In, "in", None),
                                                (PortDirection::Out, "out", None),
                                                (PortDirection::InOut, "inout", None),
                                            ],
                                            &palette,
                                        ) {
                                            let kw = match d {
                                                PortDirection::In => "in",
                                                PortDirection::Out => "out",
                                                PortDirection::InOut => "inout",
                                            };
                                            action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::SetDirection {
                                                    file: decl_file.clone(),
                                                    owner_name: decl_owner.clone(),
                                                    element_name: port_name.clone(),
                                                    direction: Some(kw.to_string()),
                                                },
                                            ));
                                        }
                                        if explicit_dir.is_some()
                                            && eff_type.is_some()
                                            && mini_icon_button(
                                                ui,
                                                UiIcon::Reset,
                                                None,
                                                tr(locale, TextKey::CanvasPortInherit),
                                                &palette,
                                            )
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
                                    });
                                },
                            );
                            property_row(ui, 82.0, "Conjugation", &palette, |ui| {
                                if ui
                                    .selectable_label(eff_conj, "~")
                                    .on_hover_text(tr(locale, TextKey::CanvasPortToggleConj))
                                    .clicked()
                                {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::TogglePortConjugation {
                                            file: decl_file.clone(),
                                            owner_name: decl_owner.clone(),
                                            port_name: port_name.clone(),
                                        },
                                    ));
                                }
                            });
                            let cur_offset = live_port.map_or(0.5, |p| p.offset);
                            let mut cur_side = eff_side;
                            let tip_t = tr(locale, TextKey::CanvasPortTop);
                            let tip_r = tr(locale, TextKey::CanvasPortRight);
                            let tip_b = tr(locale, TextKey::CanvasPortBottom);
                            let tip_l = tr(locale, TextKey::CanvasPortLeft);
                            let tip_a = tr(locale, TextKey::CanvasPortReset);
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspBorderSide),
                                &palette,
                                |ui| {
                                    if let Some(chosen) = segmented_tabs(
                                        ui,
                                        &mut cur_side,
                                        &[
                                            (Some(PortSide::Top), "T", Some(tip_t)),
                                            (Some(PortSide::Right), "R", Some(tip_r)),
                                            (Some(PortSide::Bottom), "B", Some(tip_b)),
                                            (Some(PortSide::Left), "L", Some(tip_l)),
                                            (None, "Auto", Some(tip_a)),
                                        ],
                                        &palette,
                                    ) {
                                        action = Some(InspectorAction::MovePort {
                                            node_key: node_key.clone(),
                                            port_name: port_name.clone(),
                                            placement: chosen.map(|s| PortPlacement {
                                                side: s,
                                                offset: cur_offset,
                                            }),
                                        });
                                    }
                                },
                            );
                        },
                    );
                    if wire_clicked {
                        action = Some(InspectorAction::ArmPortWire {
                            node_key: node_key.clone(),
                            port_name: port_name.clone(),
                        });
                    }
                });
        }
        SelectedTarget::Node { path, element_id } => {
            let resolved = resolve_details(graph, active_layout, element_id, Some(path));
            action =
                render_element_details(ui, resolved, draft, graph, active_layout, panel_w, locale);
        }
        SelectedTarget::Element(element_id) => {
            let resolved = resolve_details(graph, active_layout, element_id, None);
            action =
                render_element_details(ui, resolved, draft, graph, active_layout, panel_w, locale);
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
            let sym = symbol_name
                .as_deref()
                .and_then(|sn| symbols.iter().find(|s| s.name == sn))
                .or_else(|| symbols.first());

            let qn = sym
                .map(|s| s.qualified_name.clone())
                .unwrap_or_else(|| package_name.clone());
            let uuid_str = sym
                .map(|s| s.normative_uuid.clone())
                .unwrap_or_else(|| normative_library_uuid(&qn, is_kerml));

            egui::Frame::NONE
                .fill(palette.elevated_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_min_width((panel_w - 22.0).max(160.0));
                    ui.horizontal(|ui| {
                        pill_badge(
                            ui,
                            category.label(),
                            palette.info,
                            palette.info.gamma_multiply(0.16),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if header_icon_button(
                                ui,
                                UiIcon::Copy,
                                None,
                                tr(locale, TextKey::InspCopyId),
                                &palette,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(uuid_str.clone());
                            }
                            if header_icon_button(
                                ui,
                                UiIcon::Code,
                                None,
                                "Open Library Source",
                                &palette,
                            )
                            .clicked()
                            {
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
                    });
                    ui.add_space(3.0);
                    let title = sym
                        .map(|s| s.name.as_str())
                        .unwrap_or(package_name.as_str());
                    ui.label(
                        RichText::new(title)
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    wrapped_label(
                        ui,
                        RichText::new(qn.replace("::", " › "))
                            .small()
                            .monospace()
                            .color(palette.text_muted),
                    );
                });
            ui.add_space(6.0);

            ScrollArea::vertical()
                .id_salt("inspector_lib_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let import_pkg_target = section_card(
                        ui,
                        &palette,
                        tr(locale, TextKey::InspSectionIdentity),
                        None,
                        |ui| {
                            graph.packages.values().next().and_then(|pkg| {
                                ui.small_button(format!("+ import {package_name}::*"))
                                    .clicked()
                                    .then(|| (pkg.span.file.clone(), pkg.name.clone()))
                            })
                        },
                        |ui| {
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspLibPackage),
                                &palette,
                                |ui| wrapped_label(ui, package_name),
                            );
                            if let Some(s) = sym {
                                property_row(
                                    ui,
                                    82.0,
                                    tr(locale, TextKey::InspLibSymbol),
                                    &palette,
                                    |ui| wrapped_label(ui, format!("{} {}", s.kind, s.name)),
                                );
                            }
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspLibFile),
                                &palette,
                                |ui| wrapped_label(ui, RichText::new(rel_path).small().weak()),
                            );
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspLibUuid),
                                &palette,
                                |ui| {
                                    wrapped_label(
                                        ui,
                                        RichText::new(&uuid_str).monospace().small().weak(),
                                    );
                                },
                            );
                        },
                    );
                    if let Some((pkg_file, pkg_name)) = import_pkg_target {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::AddPackageImport {
                                file: pkg_file,
                                package_name: pkg_name,
                                target: format!("{package_name}::*"),
                                is_private: true,
                            },
                        ));
                    }

                    if let Some(doc) = sym.and_then(|s| s.doc.as_deref()) {
                        ui.add_space(6.0);
                        section_card(
                            ui,
                            &palette,
                            "Documentation",
                            None,
                            |_| {},
                            |ui| wrapped_label(ui, doc),
                        );
                    }
                });
        }
    }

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
