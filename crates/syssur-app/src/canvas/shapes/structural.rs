use super::*;

impl DiagramCanvas {
    pub(super) fn paint_generic_element(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            lod,
            selected,
            is_container,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((10.0 * self.zoom).clamp(4.0, 13.0) as u8)
        };
        let bs = ShapePalette::from_theme(palette).generic;
        let fill = if is_container {
            bs.container_fill
        } else {
            bs.fill
        };
        let (default_border, container_title_col, stereo_col, title_col, div_col, meta_col) = (
            bs.border,
            bs.title,
            bs.stereo,
            bs.title,
            bs.divider,
            bs.meta_text,
        );
        let is_abs = is_abstract_meta(meta);
        let is_ref = meta.is_some_and(|m| m.stereotype.contains("ref ")) || is_variation_meta(meta);
        let border_stroke = Stroke::new(
            if selected { 2.2 } else { 1.2 },
            if selected { sel_stroke } else { default_border },
        );
        painter.rect_filled(rect, radius, fill);
        if is_ref {
            paint_dashed_rect(painter, rect, border_stroke);
        } else {
            painter.rect_stroke(rect, radius, border_stroke, StrokeKind::Inside);
        }
        if lod != RenderLod::Macro {
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«element»");
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) if sp == node.label => format!(":>> {}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            if is_container {
                paint_styled_text(
                    painter,
                    rect.left_top() + Vec2::new(10.0 * self.zoom, 7.0 * self.zoom),
                    Align2::LEFT_TOP,
                    &format!("{stereo} {title}"),
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                    container_title_col,
                    is_abs,
                );
                if lod == RenderLod::Micro {
                    let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);
                    let mut next_div_y = rect.top() + 28.0 * self.zoom;
                    if !attrs.is_empty() {
                        self.paint_meta_compartment(ctx, 29.0, div_col, meta_col, attrs);
                        let shown = attrs.len().min(8);
                        next_div_y = rect.top() + (34.0 + shown as f32 * 14.5 + 4.0) * self.zoom;
                    }
                    if let Some(child_comp) = ctx.children_compartment {
                        if next_div_y + 14.0 * self.zoom < rect.bottom() {
                            painter.line_segment(
                                [
                                    Pos2::new(rect.left() + 1.0, next_div_y),
                                    Pos2::new(rect.right() - 1.0, next_div_y),
                                ],
                                Stroke::new(1.0, div_col),
                            );
                            painter.text(
                                Pos2::new(rect.center().x, next_div_y + 2.5 * self.zoom),
                                Align2::CENTER_TOP,
                                child_comp,
                                FontId::proportional((10.0 * self.zoom).clamp(8.0, 12.5)),
                                palette.text_muted,
                            );
                        }
                    }
                }
            } else {
                painter.text(
                    Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                    Align2::CENTER_TOP,
                    stereo,
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                    stereo_col,
                );
                paint_styled_text(
                    painter,
                    Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                    Align2::CENTER_TOP,
                    &title,
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.0)),
                    title_col,
                    is_abs,
                );
                if lod == RenderLod::Micro {
                    if let Some(attrs) = meta
                        .map(|m| m.attributes.as_slice())
                        .filter(|a| !a.is_empty())
                    {
                        self.paint_meta_compartment(ctx, 39.0, div_col, meta_col, attrs);
                    }
                }
            }
            self.paint_node_badges(painter, meta, rect, lod, palette);
        }
    }

    pub(super) fn paint_meta_compartment(
        &self,
        ctx: &NodePaintCtx<'_>,
        top_offset: f32,
        divider_col: Color32,
        text_col: Color32,
        attrs: &[String],
    ) {
        let NodePaintCtx {
            painter,
            rect,
            palette,
            ..
        } = *ctx;
        let mut y = rect.top() + top_offset * self.zoom;
        if y + 10.0 * self.zoom > rect.bottom() {
            return;
        }
        painter.line_segment(
            [
                Pos2::new(rect.left() + 1.0, y),
                Pos2::new(rect.right() - 1.0, y),
            ],
            Stroke::new(1.0, divider_col),
        );
        y += 5.0 * self.zoom;
        let row_h = 14.5 * self.zoom;
        let sec_h = 12.5 * self.zoom;
        let font = FontId::proportional((10.5 * self.zoom).clamp(8.0, 13.0));
        let sec_font = FontId::proportional((9.5 * self.zoom).clamp(7.5, 11.5));
        let sec_col = ShapePalette::from_theme(palette).meta_section;
        let max_show = 18usize;
        for (idx, item) in attrs.iter().take(max_show).enumerate() {
            if let Some(sec_name) = item.strip_prefix("## ") {
                if idx > 0 {
                    if y + 4.0 * self.zoom > rect.bottom() {
                        break;
                    }
                    painter.line_segment(
                        [
                            Pos2::new(rect.left() + 1.0, y),
                            Pos2::new(rect.right() - 1.0, y),
                        ],
                        Stroke::new(1.0, divider_col),
                    );
                    y += 3.0 * self.zoom;
                }
                if y + sec_h > rect.bottom() {
                    break;
                }
                painter.text(
                    Pos2::new(rect.center().x, y),
                    Align2::CENTER_TOP,
                    sec_name,
                    sec_font.clone(),
                    sec_col,
                );
                y += sec_h;
                continue;
            }
            if y + row_h > rect.bottom() {
                break;
            }
            painter.text(
                Pos2::new(rect.left() + 8.0 * self.zoom, y),
                Align2::LEFT_TOP,
                item,
                font.clone(),
                text_col,
            );
            y += row_h;
        }
        if attrs.len() > max_show && y + row_h <= rect.bottom() {
            painter.text(
                Pos2::new(rect.left() + 8.0 * self.zoom, y),
                Align2::LEFT_TOP,
                format!("+{} more", attrs.len() - max_show),
                font,
                palette.text_muted,
            );
        }
    }

    pub(super) fn paint_part_block(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            meta,
            rect,
            origin,
            lod,
            selected,
            is_container,
            paint_ports,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        // SysML v2 Table 4 PartBlock rendering:
        // Sharp square corners for definitions (`part def`), rounded corners for usages (`part`).
        let is_def = meta.is_some_and(|m| m.is_def);
        let origin_kind = meta.map(|m| &m.origin);
        let is_inherited = matches!(origin_kind, Some(FeatureOrigin::Inherited(_)));

        let sp = ShapePalette::from_theme(palette);
        let pc = sp.part;
        let fill = match (is_def, is_container, is_inherited) {
            (true, true, _) => pc.def_container_fill,
            (true, false, true) => pc.def_inherited_fill,
            (true, false, false) => pc.def_fill,
            (false, true, _) => pc.usage_container_fill,
            (false, false, true) => pc.usage_inherited_fill,
            (false, false, false) => pc.usage_fill,
        };
        let border_color = if selected {
            sel_stroke
        } else if matches!(origin_kind, Some(FeatureOrigin::Redefined(_))) {
            pc.redefined_border
        } else if is_def {
            pc.def_border
        } else {
            pc.usage_border
        };

        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((11.0 * self.zoom).clamp(4.0, 14.0) as u8)
        };
        let is_abs = is_abstract_meta(meta);
        let part_stroke = Stroke::new(if selected { 2.2 } else { 1.3 }, border_color);
        painter.rect_filled(rect, radius, fill);
        if is_inherited || is_variation_meta(meta) {
            paint_dashed_rect(painter, rect, part_stroke);
        } else {
            painter.rect_stroke(rect, radius, part_stroke, StrokeKind::Inside);
        }

        if lod == RenderLod::Macro {
            return;
        }

        let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
            painter.with_clip_rect(rect.shrink(2.0))
        } else {
            painter.clone()
        };

        // Line 1: Centered SysML v2 stereotype guillemets («part def», «abstract part def», «part», ...)
        let stereo = meta
            .map(|m| m.stereotype.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_def { "«part def»" } else { "«part»" });
        let stereo_color = if is_def {
            pc.def_stereo
        } else {
            pc.usage_stereo
        };
        text_painter.text(
            Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
            Align2::CENTER_TOP,
            stereo,
            FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
            stereo_color,
        );

        // Line 2: Centered Name Compartment header (<shortId> ^name : Type [mult] or Name :> Super)
        let short_badge = meta
            .and_then(|m| m.short_id.as_deref())
            .map(|s| format!("<{s}> "))
            .unwrap_or_default();
        let inh_prefix = if is_inherited { "^" } else { "" };
        let type_or_spec = if is_def {
            meta.and_then(|m| m.specializes.as_deref())
                .map(|sp| format!(" :> {sp}"))
                .unwrap_or_default()
        } else {
            meta.and_then(|m| m.type_name.as_deref())
                .map(|tn| format!(" : {tn}"))
                .unwrap_or_default()
        };
        let mult_suffix = meta
            .and_then(|m| m.multiplicity)
            .map(|m| format!(" [{m}]"))
            .unwrap_or_default();
        let header_line = format!(
            "{short_badge}{inh_prefix}{}{type_or_spec}{mult_suffix}",
            node.label
        );
        let header_color = if is_inherited {
            palette.text_muted
        } else {
            palette.text_primary
        };
        paint_styled_text(
            &text_painter,
            Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
            Align2::CENTER_TOP,
            &header_line,
            FontId::proportional((13.5 * self.zoom).clamp(10.0, 19.0)),
            header_color,
            is_abs,
        );

        // Line 3 (optional): Subsets / Redefines subtitle
        let origin_sub = match origin_kind {
            Some(FeatureOrigin::Subsetted(t)) => Some(format!("subsets {}", t.short_name())),
            Some(FeatureOrigin::Redefined(t)) => Some(format!("redefines {}", t.short_name())),
            _ => None,
        };
        if let Some(ref sub) = origin_sub {
            text_painter.text(
                Pos2::new(rect.center().x, rect.top() + 36.0 * self.zoom),
                Align2::CENTER_TOP,
                sub,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                pc.subset_sub,
            );
        }

        let name_comp_h = if origin_sub.is_some() {
            PART_NAME_COMP_SUB_H
        } else {
            PART_NAME_COMP_H
        };
        let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);

        if lod == RenderLod::Micro {
            // Horizontal compartment divider separating Name Compartment from compartments below
            if is_container || !attrs.is_empty() {
                let div_y = (rect.top() + name_comp_h * self.zoom).min(rect.bottom() - 4.0);
                painter.line_segment(
                    [
                        Pos2::new(rect.left(), div_y),
                        Pos2::new(rect.right(), div_y),
                    ],
                    Stroke::new(1.0, border_color),
                );
            }

            if !attrs.is_empty() {
                let div_y = rect.top() + name_comp_h * self.zoom;
                let has_sections = attrs.iter().any(|a| a.starts_with("## "));
                let mut y_off = div_y;
                if has_sections {
                    let max_show = if is_container { 8 } else { 14 };
                    y_off += 5.0 * self.zoom;
                    for (idx, item) in attrs.iter().take(max_show).enumerate() {
                        if let Some(sec_name) = item.strip_prefix("## ") {
                            if idx > 0 {
                                if y_off + 4.0 * self.zoom > rect.bottom() {
                                    break;
                                }
                                painter.line_segment(
                                    [
                                        Pos2::new(rect.left(), y_off),
                                        Pos2::new(rect.right(), y_off),
                                    ],
                                    Stroke::new(1.0, border_color),
                                );
                                y_off += 3.0 * self.zoom;
                            }
                            if y_off + 12.0 * self.zoom > rect.bottom() {
                                break;
                            }
                            text_painter.text(
                                Pos2::new(rect.center().x, y_off),
                                Align2::CENTER_TOP,
                                sec_name,
                                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                                palette.text_muted,
                            );
                            y_off += 12.5 * self.zoom;
                            continue;
                        }
                        if y_off + 12.0 * self.zoom > rect.bottom() {
                            break;
                        }
                        let attr_col = if item.starts_with('^') {
                            palette.text_muted
                        } else {
                            pc.attr_text
                        };
                        text_painter.text(
                            Pos2::new(rect.left() + 8.0 * self.zoom, y_off),
                            Align2::LEFT_TOP,
                            item,
                            FontId::monospace((11.5 * self.zoom).clamp(8.5, 15.0)),
                            attr_col,
                        );
                        y_off += 14.5 * self.zoom;
                    }
                } else {
                    text_painter.text(
                        Pos2::new(rect.center().x, div_y + 3.0 * self.zoom),
                        Align2::CENTER_TOP,
                        "attributes",
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        palette.text_muted,
                    );
                    y_off = div_y + PART_ATTR_HEADER_H * self.zoom;
                    for attr in attrs.iter().take(MAX_VISIBLE_BLOCK_ATTRS) {
                        if y_off + 12.0 * self.zoom > rect.bottom() {
                            break;
                        }
                        let attr_col = if attr.starts_with('^') {
                            palette.text_muted
                        } else {
                            pc.attr_text
                        };
                        text_painter.text(
                            Pos2::new(rect.left() + 8.0 * self.zoom, y_off),
                            Align2::LEFT_TOP,
                            attr,
                            FontId::monospace((11.5 * self.zoom).clamp(8.5, 15.0)),
                            attr_col,
                        );
                        y_off += PART_ATTR_ROW_H * self.zoom;
                    }
                    if attrs.len() > MAX_VISIBLE_BLOCK_ATTRS
                        && y_off + 12.0 * self.zoom <= rect.bottom()
                    {
                        text_painter.text(
                            Pos2::new(rect.left() + 8.0 * self.zoom, y_off),
                            Align2::LEFT_TOP,
                            format!("… (+{} more)", attrs.len() - MAX_VISIBLE_BLOCK_ATTRS),
                            FontId::monospace((11.5 * self.zoom).clamp(8.5, 15.0)),
                            palette.text_muted,
                        );
                        y_off += PART_ATTR_ROW_H * self.zoom;
                    }
                }
                if is_container {
                    let parts_div_y =
                        (y_off + PART_PARTS_DIV_PAD * self.zoom).min(rect.bottom() - 4.0);
                    painter.line_segment(
                        [
                            Pos2::new(rect.left(), parts_div_y),
                            Pos2::new(rect.right(), parts_div_y),
                        ],
                        Stroke::new(1.0, border_color),
                    );
                    text_painter.text(
                        Pos2::new(rect.center().x, parts_div_y + 3.0 * self.zoom),
                        Align2::CENTER_TOP,
                        ctx.children_compartment.unwrap_or("parts"),
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        palette.text_muted,
                    );
                }
            }
        }

        if lod == RenderLod::Micro && paint_ports {
            let nkey = node.path.canonical_key();
            for port in &node.ports {
                self.paint_port(painter, &nkey, port, origin, palette);
            }
        }
        self.paint_node_badges(painter, meta, rect, lod, palette);
    }

    pub(super) fn paint_node_badges(
        &self,
        painter: &egui::Painter,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        palette: &ThemePalette,
    ) {
        if lod == RenderLod::Macro {
            return;
        }
        let Some(badges) = meta.map(|m| m.badges.as_slice()).filter(|b| !b.is_empty()) else {
            return;
        };
        let mut right_x = rect.right() - 4.0 * self.zoom;
        let top_y = rect.top() + 3.0 * self.zoom;
        let font = FontId::proportional((9.0 * self.zoom).clamp(7.5, 11.5));
        for (label, [r, g, b]) in badges.iter().take(3) {
            let pill_w = ((label.chars().count() as f32 * 5.6 + 8.0) * self.zoom).max(20.0);
            let pill_h = (13.0 * self.zoom).clamp(10.0, 17.0);
            let pill_left = right_x - pill_w;
            if pill_left < rect.left() + 4.0 {
                break;
            }
            let pill_rect =
                Rect::from_min_size(Pos2::new(pill_left, top_y), Vec2::new(pill_w, pill_h));
            let (col, bg) = ShapePalette::from_theme(palette).badge_colors(*r, *g, *b);
            painter.rect_filled(pill_rect, CornerRadius::same(4), bg);
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(4),
                Stroke::new(0.9, col),
                StrokeKind::Inside,
            );
            painter.text(
                pill_rect.center(),
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                col,
            );
            right_x = pill_left - 3.0 * self.zoom;
        }
    }

    pub(in crate::canvas) fn paint_port(
        &self,
        painter: &egui::Painter,
        node_key: &str,
        port: &PositionedPort,
        origin: Pos2,
        palette: &ThemePalette,
    ) {
        let p = self.world_to_screen(Pos2::new(port.anchor.x, port.anchor.y), origin);
        let sz = 6.0 * self.zoom.clamp(0.6, 1.5);
        let box_rect = Rect::from_center_size(p, Vec2::splat(sz * 2.0));
        let port_color = if port.is_conjugated {
            palette.port_conjugated
        } else {
            palette.port_normal
        };
        let is_active = matches!(&self.mode, InteractionMode::PortDrag(d) if d.node_key == node_key && d.port_name == port.name)
            || self
                .selected_port
                .as_ref()
                .is_some_and(|(nk, pn)| nk == node_key && pn == &port.name)
            || self.wire_armed_port.as_ref().is_some_and(|(ep, _)| {
                ep.node_path.canonical_key() == node_key && ep.port_name == port.name
            });
        painter.rect_filled(box_rect, 2.0, palette.port_bg);
        painter.rect_stroke(
            box_rect,
            2.0,
            Stroke::new(if is_active { 2.2 } else { 1.2 }, port_color),
            StrokeKind::Inside,
        );
        if is_active {
            painter.circle_stroke(p, sz * 1.8, Stroke::new(1.4, palette.selection_ring));
        }

        let eff = port.direction.effective_direction(port.is_conjugated);
        let inward = match port.side {
            PortSide::Top => Vec2::new(0.0, 1.0),
            PortSide::Bottom => Vec2::new(0.0, -1.0),
            PortSide::Left => Vec2::new(1.0, 0.0),
            PortSide::Right => Vec2::new(-1.0, 0.0),
        };
        let arrow_stroke = Stroke::new(1.3, port_color);
        let half = sz * 0.62;
        let head = sz * 0.38;
        let draw_head = |tip: Pos2, dir: Vec2| {
            let perp = Vec2::new(-dir.y, dir.x);
            painter.line_segment([tip, tip - dir * head + perp * head], arrow_stroke);
            painter.line_segment([tip, tip - dir * head - perp * head], arrow_stroke);
        };
        let a = p - inward * half;
        let b = p + inward * half;
        painter.line_segment([a, b], arrow_stroke);
        match eff {
            PortDirection::In => draw_head(b, inward),
            PortDirection::Out => draw_head(a, -inward),
            PortDirection::InOut => {
                draw_head(b, inward);
                draw_head(a, -inward);
            }
        }
        if (self.show_port_labels && self.zoom >= 0.45) || is_active {
            let label = if port.is_conjugated {
                format!("~{}", port.name)
            } else {
                port.name.clone()
            };
            // Stagger facing horizontal port labels (Right up, Left down) + tinted pill to avoid collisions.
            let (label_offset, align) = match port.side {
                PortSide::Top => (Vec2::new(sz + 4.0, -(sz + 3.0)), Align2::LEFT_BOTTOM),
                PortSide::Bottom => (Vec2::new(sz + 4.0, sz + 3.0), Align2::LEFT_TOP),
                PortSide::Left => (Vec2::new(-(sz + 5.0), 11.0), Align2::RIGHT_CENTER),
                PortSide::Right => (Vec2::new(sz + 5.0, -11.0), Align2::LEFT_CENTER),
            };
            let font = FontId::monospace((11.0 * self.zoom).clamp(8.5, 14.0));
            let label_pos = p + label_offset;
            let galley = painter.layout_no_wrap(label, font, port_color);
            let text_rect = align.anchor_size(label_pos, galley.size());
            let pill_rect = text_rect.expand2(Vec2::new(4.0, 2.0));
            painter.rect_filled(
                pill_rect,
                CornerRadius::same(3),
                Color32::from_rgba_unmultiplied(
                    palette.canvas_bg.r(),
                    palette.canvas_bg.g(),
                    palette.canvas_bg.b(),
                    228,
                ),
            );
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(3),
                Stroke::new(0.8, palette.border_hairline),
                StrokeKind::Inside,
            );
            painter.galley(text_rect.min, galley, port_color);
        }
    }
}
