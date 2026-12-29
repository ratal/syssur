//! Spotlight-style `Ctrl+K` / `Cmd+K` Command & Symbol Palette for fuzzy navigation
//! across model elements, views, IDE actions, and quick-CLI commands (`> part x : T`).

use super::icons::{paint_icon, UiIcon};
use super::theme::{paint_modal_backdrop, ThemeMode, ThemePalette};
use crate::i18n::{tr, Locale, TextKey};
use egui::{Align2, Color32, CornerRadius, Key, Order, RichText, ScrollArea, Stroke, TextEdit};
use std::sync::Arc;
use syssur_model::{DefinitionGraph, ElementId};

/// Entries computed for one set of inputs, so an open palette does not rescan the model
/// on every frame.
#[derive(Clone, Debug)]
struct CachedEntries {
    query: String,
    graph: Arc<DefinitionGraph>,
    locale: Locale,
    theme: ThemeMode,
    entries: Arc<[PaletteEntry]>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CommandPaletteState {
    pub(crate) open: bool,
    pub(crate) query: String,
    pub(crate) selected_idx: usize,
    pub(crate) just_opened: bool,
    pub(crate) opened_frame: u64,
    pub(crate) focus_requests_left: u8,
    cached: Option<CachedEntries>,
}

impl CommandPaletteState {
    pub(crate) fn open_fresh(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected_idx = 0;
        self.just_opened = true;
        self.focus_requests_left = 2;
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.just_opened = false;
        self.focus_requests_left = 0;
        self.cached = None;
    }

    fn entries(
        &mut self,
        graph: &Arc<DefinitionGraph>,
        locale: Locale,
        theme: ThemeMode,
    ) -> Arc<[PaletteEntry]> {
        if let Some(cached) = self.cached.as_ref().filter(|cached| {
            Arc::ptr_eq(&cached.graph, graph)
                && cached.query == self.query
                && cached.locale == locale
                && cached.theme == theme
        }) {
            return Arc::clone(&cached.entries);
        }
        let palette = ThemePalette::for_mode(theme);
        let entries: Arc<[PaletteEntry]> =
            build_palette_entries(&self.query, graph, locale, &palette).into();
        self.cached = Some(CachedEntries {
            query: self.query.clone(),
            graph: Arc::clone(graph),
            locale,
            theme,
            entries: Arc::clone(&entries),
        });
        entries
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteCommand {
    Save,
    AutoLayout,
    FitView,
    ToggleTheme,
    ToggleExplorer,
    ToggleInspector,
    OpenVerification,
    OpenTraceability,
    OpenHara,
    OpenTara,
    OpenVariability,
    OpenSimulation,
    OpenTradeStudies,
    OpenAi,
    OpenSettings,
    OpenAlm,
    ImportSysmlV1,
    OpenDocGen,
    ToggleFocusMode,
    TogglePortLabels,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PaletteOutcome {
    SelectElement(ElementId),
    OpenView(ElementId),
    RunCommand(PaletteCommand),
    RunQuickCli(String),
}

#[derive(Clone, Debug)]
pub(crate) struct PaletteEntry {
    pub(crate) badge: String,
    pub(crate) badge_color: Color32,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) outcome: PaletteOutcome,
    score: i32,
}

fn fuzzy_score(haystack: &str, query_lower: &str) -> Option<i32> {
    if query_lower.is_empty() {
        return Some(1);
    }
    let h = haystack.to_ascii_lowercase();
    if h == query_lower {
        return Some(1000);
    }
    if h.starts_with(query_lower) {
        return Some(750);
    }
    if let Some(pos) = h.find(query_lower) {
        return Some(500 - (pos as i32).min(200));
    }
    // Check all space-separated tokens appear anywhere in haystack
    let tokens: Vec<&str> = query_lower.split_whitespace().collect();
    if !tokens.is_empty() && tokens.iter().all(|tok| h.contains(tok)) {
        return Some(320);
    }
    // Ordered character subsequence match
    let mut q_chars = query_lower.chars().filter(|c| !c.is_whitespace());
    let Some(mut target) = q_chars.next() else {
        return Some(1);
    };
    let mut matched = 0i32;
    for c in h.chars() {
        if c == target {
            matched += 1;
            match q_chars.next() {
                Some(next) => target = next,
                None => return Some(120 + matched),
            }
        }
    }
    None
}

fn looks_like_quick_cli(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with('>')
        || lower.starts_with("part ")
        || lower.starts_with("pkg ")
        || lower.starts_with("state ")
        || lower.starts_with("use case ")
        || lower.starts_with("del ")
}

pub(crate) fn build_palette_entries(
    query: &str,
    graph: &DefinitionGraph,
    locale: Locale,
    palette: &ThemePalette,
) -> Vec<PaletteEntry> {
    let trimmed = query.trim();
    let mut out = Vec::new();

    if looks_like_quick_cli(trimmed) {
        let cli_cmd = trimmed
            .strip_prefix('>')
            .unwrap_or(trimmed)
            .trim()
            .to_string();
        if !cli_cmd.is_empty() {
            out.push(PaletteEntry {
                badge: tr(locale, TextKey::CmdPalKindCli).to_string(),
                badge_color: palette.warning,
                title: cli_cmd.clone(),
                subtitle: "part x : T | pkg P | state S | use case U | del X".to_string(),
                outcome: PaletteOutcome::RunQuickCli(cli_cmd),
                score: 2000,
            });
        }
        if trimmed.starts_with('>') {
            return out;
        }
    }

    let q_lower = trimmed.to_ascii_lowercase();

    // 1. Workspace Actions
    let actions: &[(PaletteCommand, TextKey, &str)] = &[
        (PaletteCommand::Save, TextKey::Save, "Ctrl+S"),
        (PaletteCommand::AutoLayout, TextKey::AutoLayout, ""),
        (PaletteCommand::FitView, TextKey::Fit, ""),
        (
            PaletteCommand::ToggleTheme,
            TextKey::CmdPalActToggleTheme,
            "",
        ),
        (
            PaletteCommand::ToggleFocusMode,
            TextKey::CmdPalActToggleFocus,
            "",
        ),
        (
            PaletteCommand::TogglePortLabels,
            TextKey::CmdPalActTogglePorts,
            "",
        ),
        (
            PaletteCommand::ToggleExplorer,
            TextKey::CmdPalActToggleExplorer,
            "",
        ),
        (
            PaletteCommand::ToggleInspector,
            TextKey::CmdPalActToggleInspector,
            "",
        ),
        (
            PaletteCommand::OpenVerification,
            TextKey::CmdPalActOpenVerification,
            "",
        ),
        (
            PaletteCommand::OpenTraceability,
            TextKey::CmdPalActOpenTraceability,
            "",
        ),
        (PaletteCommand::OpenHara, TextKey::CmdPalActOpenHara, ""),
        (PaletteCommand::OpenTara, TextKey::CmdPalActOpenTara, ""),
        (
            PaletteCommand::OpenVariability,
            TextKey::CmdPalActOpenVariability,
            "",
        ),
        (
            PaletteCommand::OpenSimulation,
            TextKey::CmdPalActOpenSimulation,
            "",
        ),
        (
            PaletteCommand::OpenTradeStudies,
            TextKey::CmdPalActOpenTradeStudies,
            "",
        ),
        (PaletteCommand::OpenAi, TextKey::CmdPalActOpenAi, ""),
        (
            PaletteCommand::OpenSettings,
            TextKey::CmdPalActOpenSettings,
            "",
        ),
        (PaletteCommand::OpenAlm, TextKey::CmdPalActOpenAlm, ""),
        (PaletteCommand::ImportSysmlV1, TextKey::ImportSysmlV1, ""),
        (PaletteCommand::OpenDocGen, TextKey::DocGenOpen, ""),
    ];
    let action_badge = tr(locale, TextKey::CmdPalKindAction).to_string();
    for &(cmd, key, shortcut) in actions {
        let title = tr(locale, key).to_string();
        if let Some(score) = fuzzy_score(&title, &q_lower) {
            out.push(PaletteEntry {
                badge: action_badge.clone(),
                badge_color: palette.accent,
                title,
                subtitle: shortcut.to_string(),
                outcome: PaletteOutcome::RunCommand(cmd),
                score: score + if q_lower.is_empty() { 40 } else { 20 },
            });
        }
    }

    // 2. SysML Views
    let view_badge = tr(locale, TextKey::CmdPalKindView).to_string();
    for v in graph.views.values() {
        let hay = format!("{} {}", v.name, v.id.as_str());
        if let Some(score) = fuzzy_score(&hay, &q_lower) {
            out.push(PaletteEntry {
                badge: view_badge.clone(),
                badge_color: palette.info,
                title: v.name.clone(),
                subtitle: v.id.as_str().to_string(),
                outcome: PaletteOutcome::OpenView(v.id.clone()),
                score: score + 30,
            });
        }
    }

    // 3. Model Elements
    let mut push_elem = |kind: &str, color: Color32, name: &str, id: &ElementId| {
        let hay = format!("{name} {} {kind}", id.as_str());
        if let Some(score) = fuzzy_score(&hay, &q_lower) {
            out.push(PaletteEntry {
                badge: kind.to_string(),
                badge_color: color,
                title: name.to_string(),
                subtitle: id.as_str().to_string(),
                outcome: PaletteOutcome::SelectElement(id.clone()),
                score,
            });
        }
    };

    for pkg in graph
        .packages
        .values()
        .filter(|p| !p.is_standard && !p.is_library)
    {
        push_elem("pkg", palette.text_muted, &pkg.name, &pkg.id);
    }
    for pd in graph.part_defs.values() {
        push_elem("part def", palette.info, &pd.name, &pd.id);
    }
    for pu in graph.top_level_parts.values() {
        push_elem("part", palette.success, &pu.name, &pu.id);
    }
    for pdef in graph.port_defs.values() {
        push_elem("port def", palette.port_normal, &pdef.name, &pdef.id);
    }
    for req in graph.requirements.values() {
        push_elem("req", palette.warning, &req.name, &req.id);
    }
    for act in graph.actions.values() {
        push_elem("action", palette.info, &act.name, &act.id);
    }
    for st in graph.states.values() {
        push_elem("state", palette.port_conjugated, &st.name, &st.id);
    }
    for el in graph.generic_elements.values() {
        if el.is_anonymous {
            continue;
        }
        push_elem("elem", palette.text_muted, &el.name, &el.id);
    }

    out.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
    out.truncate(40);
    out
}

pub(crate) fn show_command_palette(
    ctx: &egui::Context,
    state: &mut CommandPaletteState,
    graph: &Arc<DefinitionGraph>,
    locale: Locale,
    theme: ThemeMode,
) -> Option<PaletteOutcome> {
    if !state.open {
        return None;
    }
    let frame_nr = ctx.cumulative_frame_nr();
    let opened_this_frame = if state.just_opened {
        state.just_opened = false;
        state.opened_frame = frame_nr;
        true
    } else {
        frame_nr == state.opened_frame
    };

    let palette = ThemePalette::for_mode(theme);
    let screen = ctx.viewport_rect();
    paint_modal_backdrop(ctx, theme);

    // Clickable scrim beneath the foreground palette absorbs clicks outside the palette
    // without leaking them to the diagram canvas underneath.
    let mut backdrop_clicked = false;
    egui::Area::new(egui::Id::unique("syssur_cmd_pal_backdrop_hit"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .default_size(screen.size())
        .fade_in(false)
        .interactable(true)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), egui::Sense::click());
            if resp.clicked() {
                backdrop_clicked = true;
            }
        });

    let entries = state.entries(graph, locale, theme);
    if entries.is_empty() {
        state.selected_idx = 0;
    } else {
        state.selected_idx = state.selected_idx.min(entries.len() - 1);
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.close();
        return None;
    }
    let mut scroll_to_selected = opened_this_frame;
    if !entries.is_empty() {
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            state.selected_idx = (state.selected_idx + 1) % entries.len();
            scroll_to_selected = true;
        } else if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            state.selected_idx = (state.selected_idx + entries.len() - 1) % entries.len();
            scroll_to_selected = true;
        }
    }

    let mut chosen: Option<PaletteOutcome> = None;
    let enter_pressed = !opened_this_frame && ctx.input(|i| i.key_pressed(Key::Enter));

    let width = (screen.width() - 40.0).clamp(320.0, 560.0);
    let max_list_h = (screen.height() * 0.48).max(180.0);
    let anchor_pos = egui::pos2(screen.center().x - width * 0.5, screen.top() + 56.0);

    let area_resp = egui::Area::new(egui::Id::unique("syssur_command_palette"))
        .order(Order::Foreground)
        .fixed_pos(anchor_pos)
        .default_size(egui::vec2(width + 22.0, (max_list_h + 64.0).min(420.0)))
        .fade_in(false)
        .interactable(true)
        .show(ctx, |ui| {
            egui::Frame::window(ui.style())
                .fill(palette.modal_bg)
                .stroke(Stroke::new(1.0, palette.border_hairline))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let (irec, _) =
                            ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                        paint_icon(
                            ui.painter(),
                            irec.shrink(1.0),
                            UiIcon::Search,
                            palette.accent,
                        );
                        let resp = ui.add(
                            TextEdit::singleline(&mut state.query)
                                .id(egui::Id::unique("syssur_cmd_pal_input"))
                                .desired_width(ui.available_width())
                                .hint_text(tr(locale, TextKey::CmdPalHint)),
                        );
                        if state.focus_requests_left > 0 {
                            resp.request_focus();
                            state.focus_requests_left = state.focus_requests_left.saturating_sub(1);
                            ctx.request_repaint();
                        }
                        if resp.changed() {
                            state.selected_idx = 0;
                            scroll_to_selected = true;
                        }
                    });
                    ui.separator();

                    if entries.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(tr(locale, TextKey::CmdPalEmpty))
                                .color(palette.text_muted),
                        );
                        ui.add_space(6.0);
                    } else {
                        ScrollArea::vertical()
                            .id_salt("syssur_cmd_pal_scroll")
                            .max_height(max_list_h)
                            .show(ui, |ui| {
                                for (idx, entry) in entries.iter().enumerate() {
                                    let is_sel = idx == state.selected_idx;
                                    let (row_rect, row_resp) = ui.allocate_exact_size(
                                        egui::vec2(ui.available_width(), 28.0),
                                        egui::Sense::click(),
                                    );
                                    if is_sel {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            5.0,
                                            palette.accent_soft,
                                        );
                                    } else if row_resp.hovered() {
                                        ui.painter().rect_filled(
                                            row_rect,
                                            5.0,
                                            palette.elevated_bg,
                                        );
                                    }
                                    let badge_pos =
                                        egui::pos2(row_rect.left() + 8.0, row_rect.center().y);
                                    ui.painter().text(
                                        badge_pos,
                                        Align2::LEFT_CENTER,
                                        &entry.badge,
                                        egui::FontId::monospace(10.5),
                                        entry.badge_color,
                                    );
                                    ui.painter().text(
                                        egui::pos2(row_rect.left() + 82.0, row_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        &entry.title,
                                        egui::FontId::proportional(13.0),
                                        palette.text_primary,
                                    );
                                    if !entry.subtitle.is_empty() {
                                        ui.painter().text(
                                            egui::pos2(row_rect.right() - 8.0, row_rect.center().y),
                                            Align2::RIGHT_CENTER,
                                            &entry.subtitle,
                                            egui::FontId::monospace(10.5),
                                            palette.text_muted,
                                        );
                                    }
                                    if is_sel && scroll_to_selected {
                                        ui.scroll_to_rect(row_rect, None);
                                    }
                                    if row_resp.clicked() {
                                        chosen = Some(entry.outcome.clone());
                                    }
                                }
                            });
                    }
                });
        });

    if enter_pressed && chosen.is_none() && !entries.is_empty() {
        chosen = Some(entries[state.selected_idx].outcome.clone());
    }

    if chosen.is_some() {
        state.close();
        return chosen;
    }

    if !opened_this_frame && (backdrop_clicked || area_resp.response.clicked_elsewhere()) {
        state.close();
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_lang::SysmlEngine;

    #[test]
    fn command_palette_ranks_views_elements_and_quick_cli() {
        let src = r#"
package Rover {
    part def Powertrain;
    part drive : Powertrain;
    view Overview : GeneralView {
        expose Rover::**;
    }
}
"#;
        let files = std::collections::BTreeMap::from([("rover.sysml".into(), src.into())]);
        let parsed = SysmlEngine::parse_workspace(&files);
        let graph = &parsed.graph;
        let palette = ThemePalette::dark();

        let cli = build_palette_entries("> part sensor : Sensor", graph, Locale::En, &palette);
        assert_eq!(cli.len(), 1);
        assert_eq!(
            cli[0].outcome,
            PaletteOutcome::RunQuickCli("part sensor : Sensor".into())
        );

        let pt = build_palette_entries("powertrain", graph, Locale::En, &palette);
        assert!(pt.iter().any(|e| matches!(
            &e.outcome,
            PaletteOutcome::SelectElement(id) if id.short_name() == "Powertrain"
        )));

        let ov = build_palette_entries("overview", graph, Locale::En, &palette);
        assert!(ov.iter().any(|e| matches!(
            &e.outcome,
            PaletteOutcome::OpenView(id) if id.short_name() == "Overview"
        )));
    }

    #[test]
    fn entries_are_reused_until_the_query_or_graph_changes() {
        let parse = |src: &str| {
            let files = std::collections::BTreeMap::from([("a.sysml".into(), src.into())]);
            Arc::new(SysmlEngine::parse_workspace(&files).graph)
        };
        let before = parse("package P { part def Wheel; }\n");
        let after = parse("package P { part def Wheel; part def WheelHub; }\n");
        let mut state = CommandPaletteState {
            query: "wheel".into(),
            ..CommandPaletteState::default()
        };

        let first = state.entries(&before, Locale::En, ThemeMode::Light);
        let again = state.entries(&before, Locale::En, ThemeMode::Light);
        assert!(Arc::ptr_eq(&first, &again));

        let updated = state.entries(&after, Locale::En, ThemeMode::Light);
        assert!(updated.iter().any(|e| e.title == "WheelHub"));

        state.query = "wheelhub".into();
        let narrowed = state.entries(&after, Locale::En, ThemeMode::Light);
        assert!(!narrowed.iter().any(|e| e.title == "Wheel"));
    }

    #[test]
    fn command_palette_stays_open_when_opened_by_click_and_closes_on_outside_click_or_escape() {
        let src = "package Rover { part def Powertrain; }\n";
        let files = std::collections::BTreeMap::from([("rover.sysml".into(), src.into())]);
        let parsed = SysmlEngine::parse_workspace(&files);
        let graph = &Arc::new(parsed.graph);

        let ctx = egui::Context::default();
        let mut state = CommandPaletteState::default();

        // Simulate clicking the top-bar search pill at (150, 18) on the exact frame open_fresh() runs:
        // pointer down + up on the same frame would trigger clicked_elsewhere() without the opened_this_frame guard.
        let click_outside_input = |pos: egui::Pos2| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            events: vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };

        // Frame 0: click on top bar opens palette; palette MUST stay open (no flash-and-close).
        state.open_fresh();
        let mut out0 = ctx.run_ui(click_outside_input(egui::pos2(150.0, 18.0)), |ui| {
            let _ = show_command_palette(ui.ctx(), &mut state, graph, Locale::Fr, ThemeMode::Light);
        });
        out0.textures_delta.clear();
        assert!(
            state.open,
            "palette must stay open on the frame it was opened via top-bar click"
        );

        // Frame 1: idle frame -> palette stays open.
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1280.0, 800.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ =
                    show_command_palette(ui.ctx(), &mut state, graph, Locale::Fr, ThemeMode::Light);
            },
        );
        out1.textures_delta.clear();
        assert!(
            state.open,
            "palette must remain open on subsequent idle frames"
        );

        // Frame 2: clicking outside the palette closes it cleanly.
        let mut out2 = ctx.run_ui(click_outside_input(egui::pos2(40.0, 700.0)), |ui| {
            let _ = show_command_palette(ui.ctx(), &mut state, graph, Locale::Fr, ThemeMode::Light);
        });
        out2.textures_delta.clear();
        assert!(
            !state.open,
            "clicking outside the palette on a later frame should close it"
        );

        // Reopen and verify Escape closes it.
        state.open_fresh();
        let mut out3 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1280.0, 800.0),
                )),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ =
                    show_command_palette(ui.ctx(), &mut state, graph, Locale::Fr, ThemeMode::Light);
            },
        );
        out3.textures_delta.clear();
        assert!(!state.open, "Escape should close the palette");
    }
}
