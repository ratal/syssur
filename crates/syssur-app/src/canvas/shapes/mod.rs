use super::edges::paint_dashed_line;
use super::shape_palette::ShapePalette;
use super::types::{InteractionMode, NodeMeta, RenderLod};
use super::DiagramCanvas;
use crate::ui::theme::ThemePalette;
use crate::views::sizing::{
    MAX_VISIBLE_BLOCK_ATTRS, PACKAGE_TAB_H, PART_ATTR_HEADER_H, PART_ATTR_ROW_H, PART_NAME_COMP_H,
    PART_NAME_COMP_SUB_H, PART_PARTS_DIV_PAD,
};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use syssur_layout::{LayoutDirection, NodeShape, PortSide, PositionedNode, PositionedPort};
use syssur_model::{FeatureOrigin, PortDirection};

pub(super) struct NodePaintCtx<'a> {
    pub painter: &'a egui::Painter,
    pub node: &'a PositionedNode,
    pub meta: Option<&'a NodeMeta>,
    pub rect: Rect,
    pub origin: Pos2,
    pub lod: RenderLod,
    pub selected: bool,
    pub is_container: bool,
    pub children_compartment: Option<&'static str>,
    pub direction: LayoutDirection,
    pub paint_ports: bool,
    pub palette: &'a ThemePalette,
}

mod behavioral;
mod control;
mod misc;
mod structural;

impl DiagramCanvas {
    pub(super) fn paint_node(&self, ctx: &NodePaintCtx<'_>) {
        match ctx.node.shape {
            NodeShape::StartCircle
            | NodeShape::DoneBullseye
            | NodeShape::ForkJoinBar
            | NodeShape::DecideDiamond
            | NodeShape::MergeDiamond
            | NodeShape::TerminateCross => self.paint_control_node(ctx),
            NodeShape::ActionBox => self.paint_action_box(ctx),
            NodeShape::StateBox => self.paint_state_box(ctx),
            NodeShape::RequirementCard | NodeShape::ConstraintCard => {
                self.paint_requirement_card(ctx);
            }
            NodeShape::CaseOval => self.paint_case_oval(ctx),
            NodeShape::ActorStickFigure => self.paint_actor_stick_figure(ctx),
            NodeShape::CommentNote => self.paint_comment_note(ctx),
            NodeShape::PackageFolder => self.paint_package_folder(ctx),
            NodeShape::GenericElement => self.paint_generic_element(ctx),
            NodeShape::Lifeline => self.paint_lifeline(ctx),
            NodeShape::PartBlock => self.paint_part_block(ctx),
        }
    }
}
