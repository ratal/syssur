use super::*;

impl SyssurApp {
    pub(crate) fn show_activity_rail(&mut self, ui: &mut Ui) {
        let locale = self.settings.locale;
        let palette = ThemePalette::for_mode(self.settings.theme);
        let active_center = self.center_dock.find_active_focused().map(|(_, t)| *t);
        let trace_active = matches!(active_center, Some(CenterTab::Traceability));
        let verify_active = matches!(active_center, Some(CenterTab::Verification));
        let hara_active = matches!(active_center, Some(CenterTab::Hara));
        let tara_active = matches!(active_center, Some(CenterTab::Tara));
        let variability_active = matches!(active_center, Some(CenterTab::Variability));
        let simulation_active = matches!(active_center, Some(CenterTab::Simulation));
        let trade_studies_active = matches!(active_center, Some(CenterTab::TradeStudies));
        let ai_active = self.inspector.open && self.inspector.tab == InspectorTab::Ai;

        egui::Panel::left("syssur_activity_rail")
            .resizable(false)
            .exact_size(42.0)
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(5, 8))
                    .stroke(egui::Stroke::new(1.0, palette.border_hairline)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

                    if rail_button(
                        ui,
                        UiIcon::Explorer,
                        self.explorer.open,
                        tr(locale, TextKey::RailExplorer),
                        &palette,
                    )
                    .clicked()
                    {
                        self.explorer.open = !self.explorer.open;
                    }

                    if rail_button(
                        ui,
                        UiIcon::Traceability,
                        trace_active,
                        tr(locale, TextKey::RailTraceability),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Traceability);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Verification,
                        verify_active,
                        tr(locale, TextKey::RailVerification),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Verification);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Safety,
                        hara_active,
                        tr(locale, TextKey::RailHara),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Hara);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Cyber,
                        tara_active,
                        tr(locale, TextKey::RailTara),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Tara);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Variability,
                        variability_active,
                        tr(locale, TextKey::RailVariability),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Variability);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Simulation,
                        simulation_active,
                        tr(locale, TextKey::RailSimulation),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Simulation);
                    }

                    if rail_button(
                        ui,
                        UiIcon::TradeStudies,
                        trade_studies_active,
                        tr(locale, TextKey::RailTradeStudies),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::TradeStudies);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Ai,
                        ai_active,
                        tr(locale, TextKey::RailAi),
                        &palette,
                    )
                    .clicked()
                    {
                        if ai_active {
                            self.inspector.open = false;
                        } else {
                            self.inspector.open = true;
                            self.inspector.tab = InspectorTab::Ai;
                        }
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        if rail_button(
                            ui,
                            UiIcon::Settings,
                            self.settings.settings_open,
                            tr(locale, TextKey::RailSettings),
                            &palette,
                        )
                        .clicked()
                        {
                            self.settings.settings_open = !self.settings.settings_open;
                        }
                        if rail_button(
                            ui,
                            UiIcon::AlmSync,
                            self.modals.alm.open,
                            tr(locale, TextKey::AlmSyncTip),
                            &palette,
                        )
                        .clicked()
                        {
                            self.modals.alm.open = !self.modals.alm.open;
                        }
                    });
                });
            });
    }
}
