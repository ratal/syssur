use crate::app::{SyssurApp, WireMode};
use crate::i18n::{tr, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use crate::ui::view_selector::{show_scope_pill, show_view_selector_popover};
use crate::views::{
    analytics::show_analytics_view, browser::show_browser_view, flow::show_flow_view,
    geometry::show_geometry_view, grid::show_grid_view, heatmap::show_heatmap_view, TabViewMode,
    ViewScope,
};
use egui::{Id, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::TabViewer;
use syssur_layout::LayoutDirection;
use syssur_model::ViewKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CenterTab {
    View(usize),
    Traceability,
    Verification,
    Hara,
    Tara,
    Variability,
    Simulation,
    TradeStudies,
}

mod panels;
mod view;

pub(crate) struct CenterTabViewer<'a> {
    pub(crate) app: &'a mut SyssurApp,
}

enum ToolbarExport {
    SaveSvg,
    SavePng,
    SavePlantUml,
    SaveMermaid,
    CopySvg,
    CopyPlantUml,
    CopyMermaid,
}

impl TabViewer for CenterTabViewer<'_> {
    type Tab = CenterTab;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::unique(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        let locale = self.app.settings.locale;
        match tab {
            CenterTab::View(id) => self
                .app
                .view_tabs
                .get(id)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| tr(locale, TextKey::TabDiagram).to_string())
                .into(),
            CenterTab::Traceability => tr(locale, TextKey::TabTraceability).into(),
            CenterTab::Verification => tr(locale, TextKey::TabVerification).into(),
            CenterTab::Hara => tr(locale, TextKey::TabHara).into(),
            CenterTab::Tara => tr(locale, TextKey::TabTara).into(),
            CenterTab::Variability => tr(locale, TextKey::TabVariability).into(),
            CenterTab::Simulation => tr(locale, TextKey::TabSimulation).into(),
            CenterTab::TradeStudies => tr(locale, TextKey::TabTradeStudies).into(),
        }
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> OnCloseResponse {
        if let CenterTab::View(tab_id) = *tab {
            self.app.view_tabs.remove(&tab_id);
            if self.app.active_view_tab == Some(tab_id) {
                self.app.active_view_tab = None;
            }
        }
        OnCloseResponse::Close
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        let locale = self.app.settings.locale;
        match *tab {
            CenterTab::View(tab_id) => view::show_view_tab(self, ui, tab_id),
            _ => panels::show_panel_tab(self, ui, *tab, locale),
        }
    }
}
