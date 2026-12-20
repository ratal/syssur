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

pub(super) fn is_abstract_meta(meta: Option<&NodeMeta>) -> bool {
    meta.is_some_and(|m| m.stereotype.contains("abstract"))
}

pub(super) fn is_variation_meta(meta: Option<&NodeMeta>) -> bool {
    meta.is_some_and(|m| m.stereotype.contains("variation") || m.stereotype.contains("variant"))
}

pub(super) fn paint_dashed_rect(painter: &egui::Painter, rect: Rect, stroke: Stroke) {
    paint_dashed_line(painter, rect.left_top(), rect.right_top(), stroke);
    paint_dashed_line(painter, rect.right_top(), rect.right_bottom(), stroke);
    paint_dashed_line(painter, rect.right_bottom(), rect.left_bottom(), stroke);
    paint_dashed_line(painter, rect.left_bottom(), rect.left_top(), stroke);
}

pub(super) fn paint_styled_text(
    painter: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font_id: FontId,
    color: Color32,
    italic: bool,
) {
    if !italic {
        painter.text(pos, align, text, font_id, color);
        return;
    }
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id,
            color,
            italics: true,
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let text_rect = align.anchor_size(pos, galley.size());
    painter.galley(text_rect.min, galley, color);
}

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
