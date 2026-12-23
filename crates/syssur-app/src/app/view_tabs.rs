use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabPreviewBanner {
    DraftPreview,
    PartialPreview,
    FrozenLastValid,
}

pub(crate) struct ViewTabState {
    pub(crate) title: String,
    pub(crate) scope: ViewScope,
    pub(crate) view_kind: ViewKind,
    pub(crate) view_mode: TabViewMode,
    pub(crate) direction: LayoutDirection,
    pub(crate) palette_open: bool,
    pub(crate) palette_search: String,
    pub(crate) active_tool: Option<&'static SysmlCatalogItem>,
    pub(crate) base_input: LayoutInput,
    pub(crate) node_positions: BTreeMap<String, Point2>,
    pub(crate) node_size_overrides: BTreeMap<String, (f32, f32)>,
    pub(crate) port_overrides: BTreeMap<(String, String), PortPlacement>,
    pub(crate) edge_overrides: BTreeMap<String, Vec<Point2>>,
    pub(crate) edge_anchor_overrides: BTreeMap<String, syssur_layout::EdgeAnchorOverride>,
    pub(crate) saved_aspect_ratio: Option<f32>,
    pub(crate) saved_layout_snapshot: Option<String>,
    pub(crate) source_layout_raw: Option<String>,
    pub(crate) layout: LayoutOutput,
    pub(crate) node_meta: BTreeMap<String, NodeMeta>,
    pub(crate) canvas: DiagramCanvas,
    pub(crate) layout_dirty: bool,
    pub(crate) needs_fit: bool,
    pub(crate) startup_autolayout_pending: bool,
    pub(crate) startup_stable_frames: u8,
    pub(crate) last_fit_viewport: egui::Vec2,
    pub(crate) browser_state: BrowserViewState,
    pub(crate) grid_state: GridViewState,
    pub(crate) geometry_state: GeometryViewState,
    pub(crate) heatmap_state: HeatmapViewState,
    pub(crate) flow_state: FlowViewState,
    pub(crate) analytics_state: AnalyticsViewState,
    pub(crate) render_as_textual: bool,
    pub(crate) preview_banner: Option<TabPreviewBanner>,
    pub(crate) last_valid_anchor: Option<live_sync::ElementIdentity>,
}

impl ViewTabState {
    pub(crate) fn new(title: String, scope: ViewScope, view_kind: ViewKind) -> Self {
        let view_mode = TabViewMode::from_view_kind(view_kind);
        let direction = default_direction_for_view(view_kind);
        Self {
            title,
            scope,
            view_kind,
            view_mode,
            direction,
            palette_open: false,
            palette_search: String::new(),
            active_tool: None,
            base_input: LayoutInput::default(),
            node_positions: BTreeMap::new(),
            node_size_overrides: BTreeMap::new(),
            port_overrides: BTreeMap::new(),
            edge_overrides: BTreeMap::new(),
            edge_anchor_overrides: BTreeMap::new(),
            saved_aspect_ratio: None,
            saved_layout_snapshot: None,
            source_layout_raw: None,
            layout: LayoutOutput::default(),
            node_meta: BTreeMap::new(),
            canvas: DiagramCanvas::default(),
            layout_dirty: false,
            needs_fit: true,
            startup_autolayout_pending: true,
            startup_stable_frames: 0,
            last_fit_viewport: egui::Vec2::ZERO,
            browser_state: BrowserViewState::default(),
            grid_state: GridViewState::default(),
            geometry_state: GeometryViewState::default(),
            heatmap_state: HeatmapViewState::default(),
            flow_state: FlowViewState::default(),
            analytics_state: AnalyticsViewState::default(),
            render_as_textual: false,
            preview_banner: None,
            last_valid_anchor: None,
        }
    }

    pub(crate) fn set_view_mode(&mut self, mode: TabViewMode) {
        self.view_mode = mode;
        self.view_kind = mode.to_view_kind();
        self.direction = mode.default_direction();
        self.render_as_textual = false;
    }

    pub(crate) fn effective_aspect_ratio(&self) -> f32 {
        self.saved_aspect_ratio.unwrap_or_else(|| {
            if self.last_fit_viewport.x > 64.0 && self.last_fit_viewport.y > 64.0 {
                (self.last_fit_viewport.x / self.last_fit_viewport.y).clamp(0.75, 2.5)
            } else {
                1.5
            }
        })
    }

    pub(crate) fn current_layout_overrides(&self) -> LayoutOverrides {
        LayoutOverrides {
            direction: Some(self.direction),
            aspect_ratio: Some(self.effective_aspect_ratio()),
            node_positions: self.node_positions.clone(),
            node_sizes: self.node_size_overrides.clone(),
            port_overrides: self.port_overrides.clone(),
            edge_waypoints: self.edge_overrides.clone(),
            edge_anchors: self.edge_anchor_overrides.clone(),
        }
    }

    pub(crate) fn has_unsaved_layout_changes(&self) -> bool {
        let default_dir = default_direction_for_view(self.view_kind);
        self.current_layout_overrides().to_dsl(default_dir) != self.saved_layout_snapshot
    }

    pub(crate) fn hydrate_from_saved_layout(&mut self, raw_dsl: Option<&str>) {
        self.source_layout_raw = raw_dsl.map(str::to_string);
        self.node_positions.clear();
        self.node_size_overrides.clear();
        self.port_overrides.clear();
        self.edge_overrides.clear();
        self.edge_anchor_overrides.clear();
        self.saved_aspect_ratio = None;
        self.direction = default_direction_for_view(self.view_kind);
        if let Some(raw) = raw_dsl.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(ov) = LayoutOverrides::parse_dsl(raw) {
                if let Some(dir) = ov.direction {
                    self.direction = dir;
                }
                self.saved_aspect_ratio = ov.aspect_ratio;
                self.node_positions = ov.node_positions;
                self.node_size_overrides = ov.node_sizes;
                self.port_overrides = ov.port_overrides;
                self.edge_overrides = ov.edge_waypoints;
                self.edge_anchor_overrides = ov.edge_anchors;
                self.startup_autolayout_pending = false;
            }
        }
        let default_dir = default_direction_for_view(self.view_kind);
        self.saved_layout_snapshot = self.current_layout_overrides().to_dsl(default_dir);
    }

    pub(crate) fn recompute_layout_only(&mut self) {
        if self.saved_aspect_ratio.is_none()
            && self.last_fit_viewport.x > 64.0
            && self.last_fit_viewport.y > 64.0
        {
            self.base_input.target_aspect_ratio =
                (self.last_fit_viewport.x / self.last_fit_viewport.y).clamp(0.75, 2.5);
        }
        let overrides = self.current_layout_overrides();
        self.layout = compute_layout_with_full_overrides(&self.base_input, &overrides);
        self.layout_dirty = false;
        self.canvas.rebuild_spatial_index(&self.layout);
    }

    pub(crate) fn apply_fast_node_move(&mut self, deltas: &[(String, f32, f32)]) {
        let mut delta_by_key: BTreeMap<&str, (f32, f32)> = BTreeMap::new();
        for &(ref key, dx, dy) in deltas {
            if let Some(node) = self.layout.nodes.get_mut(key) {
                node.rect.x += dx;
                node.rect.y += dy;
                self.node_positions.insert(
                    key.clone(),
                    Point2 {
                        x: node.rect.x,
                        y: node.rect.y,
                    },
                );
                for port in &mut node.ports {
                    port.anchor.x += dx;
                    port.anchor.y += dy;
                }
            } else {
                let entry = self
                    .node_positions
                    .entry(key.clone())
                    .or_insert(Point2 { x: 0.0, y: 0.0 });
                entry.x += dx;
                entry.y += dy;
            }
            delta_by_key.insert(key.as_str(), (dx, dy));
        }

        let edge_endpoints: BTreeMap<&str, (String, String)> = self
            .base_input
            .edges
            .iter()
            .map(|e| {
                (
                    e.id.as_str(),
                    (e.source_node.canonical_key(), e.target_node.canonical_key()),
                )
            })
            .collect();

        for edge in &mut self.layout.edges {
            if edge.waypoints.len() < 2 {
                continue;
            }
            let Some((src_key, dst_key)) = edge_endpoints.get(edge.id.as_str()) else {
                continue;
            };
            let src_delta = delta_by_key.get(src_key.as_str()).copied();
            let dst_delta = delta_by_key.get(dst_key.as_str()).copied();
            match (src_delta, dst_delta) {
                (None, None) => {}
                (Some((sdx, sdy)), Some((ddx, ddy)))
                    if (sdx - ddx).abs() < 1e-3 && (sdy - ddy).abs() < 1e-3 =>
                {
                    for wp in &mut edge.waypoints {
                        wp.x += sdx;
                        wp.y += sdy;
                    }
                    if let Some(ov_wps) = self.edge_overrides.get_mut(&edge.canonical_key) {
                        for wp in ov_wps {
                            wp.x += sdx;
                            wp.y += sdy;
                        }
                    }
                }
                (Some((dx, dy)), None) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, true, dx, dy);
                }
                (None, Some((dx, dy))) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, false, dx, dy);
                }
                (Some((sdx, sdy)), Some((ddx, ddy))) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, true, sdx, sdy);
                    shift_orthogonal_endpoint(&mut edge.waypoints, false, ddx, ddy);
                }
            }
        }
        self.canvas.rebuild_spatial_index(&self.layout);
    }
}

fn simplify_collinear_waypoints(w: &mut Vec<Point2>) {
    let mut deduped: Vec<Point2> = Vec::with_capacity(w.len());
    for &pt in w.iter() {
        if deduped
            .last()
            .is_some_and(|prev| (prev.x - pt.x).abs() < 1e-2 && (prev.y - pt.y).abs() < 1e-2)
        {
            continue;
        }
        deduped.push(pt);
    }
    if deduped.len() <= 2 {
        *w = deduped;
        return;
    }
    let mut out: Vec<Point2> = Vec::with_capacity(deduped.len());
    for pt in deduped {
        while out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let collinear_x = (a.x - b.x).abs() < 1e-2 && (b.x - pt.x).abs() < 1e-2;
            let collinear_y = (a.y - b.y).abs() < 1e-2 && (b.y - pt.y).abs() < 1e-2;
            if collinear_x || collinear_y {
                out.pop();
            } else {
                break;
            }
        }
        out.push(pt);
    }
    *w = out;
}

fn shift_orthogonal_endpoint(waypoints: &mut Vec<Point2>, is_start: bool, dx: f32, dy: f32) {
    if !is_start {
        waypoints.reverse();
    }
    simplify_collinear_waypoints(waypoints);
    let n = waypoints.len();
    if n >= 2 {
        let seg0_horiz =
            (waypoints[0].y - waypoints[1].y).abs() <= (waypoints[0].x - waypoints[1].x).abs();
        if n == 2 {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            if (waypoints[0].x - waypoints[1].x).abs() > 0.5
                && (waypoints[0].y - waypoints[1].y).abs() > 0.5
            {
                let p0 = waypoints[0];
                let p1 = waypoints[1];
                if seg0_horiz {
                    let mid_x = (p0.x + p1.x) * 0.5;
                    *waypoints = vec![
                        p0,
                        Point2 { x: mid_x, y: p0.y },
                        Point2 { x: mid_x, y: p1.y },
                        p1,
                    ];
                } else {
                    let mid_y = (p0.y + p1.y) * 0.5;
                    *waypoints = vec![
                        p0,
                        Point2 { x: p0.x, y: mid_y },
                        Point2 { x: p1.x, y: mid_y },
                        p1,
                    ];
                }
            }
        } else if n == 3 {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            if seg0_horiz {
                waypoints[1].y += dy;
            } else {
                waypoints[1].x += dx;
            }
        } else {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            waypoints[1].x += dx;
            waypoints[1].y += dy;
            if seg0_horiz {
                waypoints[2].x += dx;
            } else {
                waypoints[2].y += dy;
            }
        }
    }
    if !is_start {
        waypoints.reverse();
    }
}
