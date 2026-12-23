//! Minimal HiDPI vector icons painted via `egui::Painter` (zero external font/asset overhead).

mod buttons;
mod paint_analysis;
mod paint_canvas;
mod paint_editing;
mod paint_navigation;

use egui::{Color32, Rect};
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Explorer,
    Traceability,
    Verification,
    Ai,
    Settings,
    Search,
    Save,
    Undo,
    Redo,
    Sun,
    Moon,
    Inspector,
    Fit,
    Focus,
    CollapseAll,
    ExpandAll,
    Reveal,
    PortLabels,
    Help,
    AlmSync,
    Code,
    Copy,
    Trash,
    Swap,
    Plus,
    Edit,
    Check,
    Reset,
    Safety,
    Cyber,
    Variability,
    Simulation,
    TradeStudies,
    ViewGeneral,
    ViewInterconnection,
    ViewGeometry,
    ViewActionFlow,
    ViewState,
    ViewSequence,
    ViewUseCase,
    ViewGrid,
    ViewHeatmap,
    ViewFlow,
    ViewAnalytics,
    ScopePin,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let r = s * 0.38;
    let stroke = egui::Stroke::new((s * 0.085).clamp(1.2, 1.9), color);
    let handled = paint_navigation::paint(painter, icon, s, c, r, stroke, color)
        || paint_editing::paint(painter, icon, c, r, stroke, color)
        || paint_canvas::paint(painter, icon, c, r, stroke, color)
        || paint_analysis::paint(painter, icon, c, r, stroke, color);
    debug_assert!(handled, "ui icon variant is not implemented");
}

pub use buttons::{header_icon_button, icon_button, mini_icon_button, rail_button};
