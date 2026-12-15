use super::types::{CanvasAction, InteractionMode, NodeMeta, PortEndpoint, RelationshipPickState};
use super::DiagramCanvas;
use crate::catalog::{
    catalog_item_row, catalog_relationships, has_items_for_context, show_create_submenus,
    CreateContext,
};
use crate::i18n::{tr, Locale, TextKey};
use egui::{Color32, Pos2, RichText, Ui};
use std::collections::BTreeMap;
use syssur_cmd::SyssurCommand;
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::RelationshipKind;

pub(super) struct ContextMenuCtx<'a> {
    pub layout: &'a LayoutOutput,
    pub meta_by_key: &'a BTreeMap<String, NodeMeta>,
    pub package_names: &'a [String],
    pub active_file: &'a str,
    pub locale: Locale,
}

impl DiagramCanvas {
    pub(super) fn show_pending_choice_popup(
        &mut self,
        ui: &mut Ui,
        locale: Locale,
        action: &mut Option<CanvasAction>,
    ) {
        if !matches!(self.mode, InteractionMode::PendingChoice(_)) {
            return;
        }
        let act_ref = action;
        if let InteractionMode::PendingChoice(mut choice) = std::mem::take(&mut self.mode) {
            let mut keep = true;
            let area_resp = egui::Area::new(egui::Id::unique("connector_disambiguation_popup"))
                .order(egui::Order::Foreground)
                .constrain(true)
                .fixed_pos(choice.screen_pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} -> {}",
                                choice.source_label, choice.target_label
                            ))
                            .strong(),
                        );
                        ui.separator();
                        for (lbl, kw) in [
                            (tr(locale, TextKey::CanvasRelConnection), "connection"),
                            (tr(locale, TextKey::CanvasRelInterface), "interface"),
                            (tr(locale, TextKey::CanvasRelFlow), "flow"),
                            (tr(locale, TextKey::CanvasRelSuccession), "succession"),
                            (tr(locale, TextKey::CanvasRelTransition), "transition"),
                            (tr(locale, TextKey::CanvasRelSatisfy), "satisfy"),
                            (tr(locale, TextKey::CanvasRelVerify), "verify"),
                            (tr(locale, TextKey::CanvasRelAllocate), "allocate"),
                            (tr(locale, TextKey::CanvasRelDependency), "dependency"),
                            (tr(locale, TextKey::CanvasRelSpecialize), "specialization"),
                        ] {
                            if ui.button(lbl).clicked() {
                                *act_ref = Some(CanvasAction::CreateRelationship {
                                    rel_keyword: kw.to_string(),
                                    source_path: choice.source_path.clone(),
                                    source_label: choice.source_label.clone(),
                                    target_label: choice.target_label.clone(),
                                });
                                keep = false;
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut choice.guard_draft)
                                    .desired_width(110.0)
                                    .hint_text(tr(locale, TextKey::CanvasGuardHint)),
                            );
                            if ui.button(tr(locale, TextKey::CanvasGuarded)).clicked()
                                && !choice.guard_draft.trim().is_empty()
                            {
                                *act_ref = Some(CanvasAction::ConnectNodes {
                                    source_path: choice.source_path.clone(),
                                    source_label: choice.source_label.clone(),
                                    target_label: choice.target_label.clone(),
                                    kind: RelationshipKind::Succession,
                                    guard: Some(choice.guard_draft.trim().to_string()),
                                });
                                keep = false;
                            }
                        });
                        if ui.button(tr(locale, TextKey::Cancel)).clicked() {
                            keep = false;
                        }
                    });
                });
            if ui.input(|i| i.key_pressed(egui::Key::Escape))
                || area_resp.response.clicked_elsewhere()
            {
                keep = false;
            }
            if keep {
                self.mode = InteractionMode::PendingChoice(choice);
            }
        }
    }

    pub(super) fn show_context_menu(
        &mut self,
        response: &egui::Response,
        menu_ctx: &ContextMenuCtx<'_>,
        action: &mut Option<CanvasAction>,
    ) {
        let ContextMenuCtx {
            layout,
            meta_by_key,
            package_names,
            active_file,
            locale,
        } = *menu_ctx;
        egui::Popup::context_menu(response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                if let Some((node_key, port_name, port_file)) = self.context_port.clone() {
                    ui.set_min_width(220.0);
                    ui.label(RichText::new(format!("Port: {port_name}")).strong());
                    ui.separator();

                    let cur_offset = layout
                        .nodes
                        .get(&node_key)
                        .and_then(|n| n.ports.iter().find(|p| p.name == port_name))
                        .map(|p| p.offset)
                        .unwrap_or(0.5);
                    for (lbl, side) in [
                        (tr(locale, TextKey::CanvasPortTop), PortSide::Top),
                        (tr(locale, TextKey::CanvasPortRight), PortSide::Right),
                        (tr(locale, TextKey::CanvasPortBottom), PortSide::Bottom),
                        (tr(locale, TextKey::CanvasPortLeft), PortSide::Left),
                    ] {
                        if ui.button(lbl).clicked() {
                            *action = Some(CanvasAction::MovePort {
                                node_key: node_key.clone(),
                                port_name: port_name.clone(),
                                placement: Some(PortPlacement {
                                    side,
                                    offset: cur_offset,
                                }),
                            });
                            ui.close();
                        }
                    }
                    if ui.button(tr(locale, TextKey::CanvasPortWire)).clicked() {
                        if let Some(pnode) = layout.nodes.get(&node_key) {
                            if let Some(pp) = pnode.ports.iter().find(|p| p.name == port_name) {
                                self.wire_armed_port = Some((
                                    PortEndpoint {
                                        node_path: pnode.path.clone(),
                                        node_label: pnode.label.clone(),
                                        port_name: pp.name.clone(),
                                        port_type: pp.type_label.clone(),
                                        direction: pp.direction,
                                        is_conjugated: pp.is_conjugated,
                                        world_pos: Pos2::new(pp.anchor.x, pp.anchor.y),
                                    },
                                    None,
                                ));
                            }
                        }
                        ui.close();
                    }
                    if ui.button(tr(locale, TextKey::CanvasPortReset)).clicked() {
                        *action = Some(CanvasAction::MovePort {
                            node_key: node_key.clone(),
                            port_name: port_name.clone(),
                            placement: None,
                        });
                        ui.close();
                    }
                    ui.separator();
                    ui.menu_button(tr(locale, TextKey::CanvasPortDirection), |ui| {
                        for (lbl, d) in [
                            (tr(locale, TextKey::CanvasPortInherit), None),
                            ("in", Some("in")),
                            ("out", Some("out")),
                            ("inout", Some("inout")),
                        ] {
                            if ui.button(lbl).clicked() {
                                *action = Some(CanvasAction::SetPortDirection {
                                    node_key: node_key.clone(),
                                    port_name: port_name.clone(),
                                    direction: d.map(str::to_string),
                                });
                                ui.close();
                            }
                        }
                    });
                    if ui
                        .button(tr(locale, TextKey::CanvasPortToggleConj))
                        .clicked()
                    {
                        *action = Some(CanvasAction::TogglePortConjugation {
                            node_key: node_key.clone(),
                            port_name: port_name.clone(),
                        });
                        ui.close();
                    }
                    if ui
                        .button(
                            RichText::new(tr(locale, TextKey::CanvasPortDelete))
                                .color(Color32::from_rgb(245, 115, 115)),
                        )
                        .clicked()
                    {
                        *action = Some(CanvasAction::ApplyCommand(SyssurCommand::DeleteElement {
                            file: port_file.clone(),
                            kind_hint: Some("port".to_string()),
                            name: port_name.clone(),
                        }));
                        ui.close();
                    }
                    return;
                }

                if let Some(edge_idx) = self.context_edge {
                    ui.set_min_width(220.0);
                    if let Some(edge) = layout.edges.get(edge_idx) {
                        let title = edge
                            .label
                            .as_deref()
                            .filter(|l| !l.trim().is_empty())
                            .map(|l| format!("{:?}: {l}", edge.kind))
                            .unwrap_or_else(|| format!("{:?} Connector", edge.kind));
                        ui.label(RichText::new(title).strong());
                        ui.separator();
                        if edge.kind != RelationshipKind::Message
                            && !edge.canonical_key.is_empty()
                            && ui.button(tr(locale, TextKey::ResetWireRouting)).clicked()
                        {
                            *action = Some(CanvasAction::ResetEdgeWaypoints {
                                canonical_key: edge.canonical_key.clone(),
                            });
                            ui.close();
                        }
                        if ui
                            .button(
                                RichText::new(tr(locale, TextKey::CanvasEdgeDelete))
                                    .color(Color32::from_rgb(245, 115, 115)),
                            )
                            .clicked()
                        {
                            *action = Some(CanvasAction::DeleteEdge { index: edge_idx });
                            ui.close();
                        }
                    }
                    return;
                }

                ui.set_min_width(250.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.context_search)
                        .hint_text(tr(locale, TextKey::CanvasSearchHint)),
                );
                let q = self.context_search.trim().to_ascii_lowercase();
                ui.separator();

                if let Some(ref ctx_path) = self.context_node.clone() {
                    let key = ctx_path.canonical_key();
                    if let Some(node) = layout.nodes.get(&key) {
                        let meta = meta_by_key.get(&key);
                        let header = match meta.and_then(|m| m.type_name.as_deref()) {
                            Some(tn) => format!("{} : {tn}", node.label),
                            None => node.label.clone(),
                        };
                        ui.label(RichText::new(header).strong());
                        ui.separator();

                        let file = meta
                            .map(|m| m.source_file.clone())
                            .unwrap_or_else(|| active_file.to_string());
                        let elem_name = ctx_path
                            .leaf()
                            .map(|l| l.short_name().to_string())
                            .unwrap_or_else(|| node.label.clone());
                        let is_view_node = meta.is_some_and(|m| {
                            let st = m.stereotype.as_str();
                            st.contains("view") && !st.contains("viewpoint")
                        });
                        if q.is_empty() && is_view_node {
                            if ui.button("Open View Diagram").clicked() {
                                if let Some(target) = ctx_path.leaf().cloned() {
                                    *action = Some(CanvasAction::OpenView { target });
                                }
                                ui.close();
                            }
                            ui.menu_button("Set Rendering...", |ui| {
                                for preset in [
                                    "asElementDiagram",
                                    "asTreeDiagram",
                                    "asInterconnectionDiagram",
                                    "asTextualNotation",
                                    "asTableDiagram",
                                ] {
                                    if ui.button(preset).clicked() {
                                        *action = Some(CanvasAction::ApplyCommand(
                                            SyssurCommand::SetViewRendering {
                                                file: file.clone(),
                                                view_name: elem_name.clone(),
                                                rendering: Some(preset.to_string()),
                                            },
                                        ));
                                        ui.close();
                                    }
                                }
                                ui.separator();
                                if ui.button("Clear Rendering").clicked() {
                                    *action = Some(CanvasAction::ApplyCommand(
                                        SyssurCommand::SetViewRendering {
                                            file: file.clone(),
                                            view_name: elem_name.clone(),
                                            rendering: None,
                                        },
                                    ));
                                    ui.close();
                                }
                            });
                            ui.menu_button("Add Filter...", |ui| {
                                for preset in [
                                    "@SysML::PartUsage",
                                    "@SysML::PartDefinition",
                                    "@SysML::RequirementUsage",
                                    "@SysML::ActionUsage",
                                    "@SysML::StateUsage",
                                ] {
                                    if ui.button(preset).clicked() {
                                        *action = Some(CanvasAction::ApplyCommand(
                                            SyssurCommand::AddViewFilter {
                                                file: file.clone(),
                                                view_name: elem_name.clone(),
                                                filter_expr: preset.to_string(),
                                            },
                                        ));
                                        ui.close();
                                    }
                                }
                            });
                            ui.separator();
                        }

                        let ctx_world = self
                            .context_world_pos
                            .map(|w| syssur_layout::Point2 { x: w.x, y: w.y });
                        let inside_ctx = CreateContext::InsideNode(node.shape);
                        let can_create_inside = has_items_for_context(inside_ctx);
                        if !q.is_empty() {
                            if can_create_inside {
                                if let Some(item) = show_create_submenus(ui, &q, inside_ctx) {
                                    *action = Some(CanvasAction::PlaceCatalogItem {
                                        item,
                                        container: Some(ctx_path.clone()),
                                        file: file.clone(),
                                        world_pos: ctx_world,
                                    });
                                    ui.close();
                                }
                            }
                        } else {
                            if can_create_inside {
                                ui.menu_button("Create inside...", |ui| {
                                    if let Some(item) = show_create_submenus(ui, "", inside_ctx) {
                                        *action = Some(CanvasAction::PlaceCatalogItem {
                                            item,
                                            container: Some(ctx_path.clone()),
                                            file: file.clone(),
                                            world_pos: ctx_world,
                                        });
                                        ui.close();
                                    }
                                });
                            }

                            ui.menu_button("Connect / Relate...", |ui| {
                                ui.set_min_width(220.0);
                                for rel in catalog_relationships() {
                                    if catalog_item_row(ui, rel, false, false).clicked() {
                                        self.rel_pick = Some(RelationshipPickState {
                                            rel_keyword: rel.keyword,
                                            rel_label: rel.label,
                                            source_path: ctx_path.clone(),
                                            source_label: node.label.clone(),
                                        });
                                        ui.close();
                                    }
                                }
                            });

                            ui.menu_button("Transform / Refactor...", |ui| {
                                ui.set_min_width(210.0);
                                if ui.button("Convert Def <-> Usage").clicked() {
                                    *action = Some(CanvasAction::ApplyCommand(
                                        SyssurCommand::ToggleDefUsage {
                                            file: file.clone(),
                                            element_name: elem_name.clone(),
                                        },
                                    ));
                                    ui.close();
                                }
                                if ui.button("Extract Definition").clicked() {
                                    let pkg = ctx_path
                                        .0
                                        .first()
                                        .and_then(|id| id.as_str().split("::").next())
                                        .unwrap_or("Model")
                                        .to_string();
                                    *action = Some(CanvasAction::ApplyCommand(
                                        SyssurCommand::ExtractDefinition {
                                            file: file.clone(),
                                            package: pkg,
                                            usage_name: elem_name.clone(),
                                            def_name: format!("{elem_name}Def"),
                                        },
                                    ));
                                    ui.close();
                                }
                                ui.menu_button("Toggle Modifier", |ui| {
                                    for m in [
                                        "abstract",
                                        "variation",
                                        "variant",
                                        "individual",
                                        "ref",
                                        "derived",
                                        "constant",
                                        "parallel",
                                    ] {
                                        if ui.button(m).clicked() {
                                            *action = Some(CanvasAction::ApplyCommand(
                                                SyssurCommand::ToggleModifier {
                                                    file: file.clone(),
                                                    element_name: elem_name.clone(),
                                                    modifier: m.to_string(),
                                                },
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                                ui.menu_button("Visibility", |ui| {
                                    for (lbl, v) in [
                                        ("default", None),
                                        ("public", Some("public")),
                                        ("private", Some("private")),
                                        ("protected", Some("protected")),
                                    ] {
                                        if ui.button(lbl).clicked() {
                                            *action = Some(CanvasAction::ApplyCommand(
                                                SyssurCommand::SetVisibility {
                                                    file: file.clone(),
                                                    element_name: elem_name.clone(),
                                                    visibility: v.map(str::to_string),
                                                },
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                                ui.menu_button("Direction", |ui| {
                                    for (lbl, d) in [
                                        ("none", None),
                                        ("in", Some("in")),
                                        ("out", Some("out")),
                                        ("inout", Some("inout")),
                                    ] {
                                        if ui.button(lbl).clicked() {
                                            *action = Some(CanvasAction::ApplyCommand(
                                                SyssurCommand::SetDirection {
                                                    file: file.clone(),
                                                    owner_name: None,
                                                    element_name: elem_name.clone(),
                                                    direction: d.map(str::to_string),
                                                },
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                                ui.menu_button("Change Kind...", |ui| {
                                    for kw in [
                                        "part",
                                        "item",
                                        "occurrence",
                                        "attribute",
                                        "action",
                                        "state",
                                        "calc",
                                        "constraint",
                                        "requirement",
                                        "concern",
                                        "case",
                                        "use case",
                                        "analysis",
                                        "verification",
                                    ] {
                                        if ui.button(kw).clicked() {
                                            *action = Some(CanvasAction::ApplyCommand(
                                                SyssurCommand::ChangeElementKind {
                                                    file: file.clone(),
                                                    element_name: elem_name.clone(),
                                                    new_keyword: kw.to_string(),
                                                },
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                                if !package_names.is_empty() {
                                    ui.menu_button("Move to Package...", |ui| {
                                        for pkg in package_names {
                                            if ui.button(pkg).clicked() {
                                                *action = Some(CanvasAction::ApplyCommand(
                                                    SyssurCommand::MoveElementToPackage {
                                                        file: file.clone(),
                                                        element_name: elem_name.clone(),
                                                        target_package: pkg.clone(),
                                                    },
                                                ));
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            });
                        }

                        ui.separator();
                        let target_def = meta
                            .and_then(|m| m.type_def.clone())
                            .or_else(|| ctx_path.leaf().cloned());
                        if let Some(def_id) = target_def {
                            if q.is_empty()
                                && ui.button(tr(locale, TextKey::CtxInspectAsRoot)).clicked()
                            {
                                *action = Some(CanvasAction::InspectAsRoot { target: def_id });
                                ui.close();
                            }
                        }
                        if (q.is_empty() || "resize".contains(&q) || "size".contains(&q))
                            && ui.button("Reset Block Size (Auto)").clicked()
                        {
                            *action = Some(CanvasAction::ResetNodeSize {
                                node_key: key.clone(),
                            });
                            ui.close();
                        }
                        if let Some(leaf) = ctx_path.leaf().cloned() {
                            if (q.is_empty() || "rename".contains(&q))
                                && ui.button(tr(locale, TextKey::CtxRenameElement)).clicked()
                            {
                                *action = Some(CanvasAction::RequestRename {
                                    element: leaf.clone(),
                                    file: file.clone(),
                                });
                                ui.close();
                            }
                            if (q.is_empty() || "delete".contains(&q) || "remove".contains(&q))
                                && ui
                                    .button(
                                        RichText::new(tr(locale, TextKey::DeleteElement))
                                            .color(Color32::from_rgb(245, 115, 115)),
                                    )
                                    .clicked()
                            {
                                *action = Some(CanvasAction::DeleteElement {
                                    element: leaf,
                                    file: file.clone(),
                                });
                                ui.close();
                            }
                        }
                        if q.is_empty() {
                            if ui.button(tr(locale, TextKey::CtxJumpToSource)).clicked() {
                                *action = Some(CanvasAction::JumpToSource {
                                    file,
                                    element: ctx_path.leaf().cloned(),
                                });
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::CtxCopyPath)).clicked() {
                                *action = Some(CanvasAction::CopyPath {
                                    path: ctx_path.to_string(),
                                });
                                ui.close();
                            }
                        }
                    }
                } else {
                    // Empty canvas context menu
                    let ctx_world = self
                        .context_world_pos
                        .map(|w| syssur_layout::Point2 { x: w.x, y: w.y });
                    if !q.is_empty() {
                        if let Some(item) = show_create_submenus(ui, &q, CreateContext::EmptyCanvas)
                        {
                            *action = Some(CanvasAction::PlaceCatalogItem {
                                item,
                                container: None,
                                file: active_file.to_string(),
                                world_pos: ctx_world,
                            });
                            ui.close();
                        }
                    } else {
                        ui.menu_button("Create SysML v2 Element...", |ui| {
                            if let Some(item) =
                                show_create_submenus(ui, "", CreateContext::EmptyCanvas)
                            {
                                *action = Some(CanvasAction::PlaceCatalogItem {
                                    item,
                                    container: None,
                                    file: active_file.to_string(),
                                    world_pos: ctx_world,
                                });
                                ui.close();
                            }
                        });
                        ui.separator();
                        if ui.button(tr(locale, TextKey::AutoLayout)).clicked() {
                            *action = Some(CanvasAction::AutoLayout);
                            ui.close();
                        }
                        if ui.button(tr(locale, TextKey::CtxFitView)).clicked() {
                            *action = Some(CanvasAction::FitView);
                            ui.close();
                        }
                    }
                }
            });
    }
}
