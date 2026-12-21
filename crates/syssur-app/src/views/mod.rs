pub(crate) mod analytics;
pub(crate) mod browser;
pub(crate) mod flow;
pub(crate) mod geometry;
pub(crate) mod grid;
pub(crate) mod heatmap;
#[cfg(test)]
mod tests;
pub(crate) mod textual;

pub(crate) use syssur_export::diagram::{
    annotations_for_element, badges_for_element, build_layout_input_for_view,
    build_use_case_layout_input, default_direction_for_view, filter_allows_element,
    find_action_recursive, find_part_usage, generic_element_metaclass, owner_short_from_port_id,
    resolve_port_usage, sizing, split_port_ref, view_filter_for_scope, ViewScope,
};
use syssur_layout::LayoutDirection;
use syssur_model::ViewKind;

/// App-level view presentation mode for a center tab.
///
/// Keeps `syssur_model::ViewKind` strictly aligned to its 8 normative OMG Clause 9
/// variants while supporting Syssur's curated `UseCase`, `Heatmap`, `Flow`, and
/// `Analytics` projections.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum TabViewMode {
    #[default]
    General,
    Interconnection,
    Geometry,
    ActionFlow,
    StateTransition,
    Sequence,
    UseCase,
    Grid,
    Heatmap,
    Flow,
    Analytics,
    Browser,
}

impl TabViewMode {
    pub(crate) const fn from_view_kind(kind: ViewKind) -> Self {
        match kind {
            ViewKind::General => Self::General,
            ViewKind::Interconnection => Self::Interconnection,
            ViewKind::ActionFlow => Self::ActionFlow,
            ViewKind::StateTransition => Self::StateTransition,
            ViewKind::Sequence => Self::Sequence,
            ViewKind::Geometry => Self::Geometry,
            ViewKind::Grid => Self::Grid,
            ViewKind::Browser => Self::Browser,
        }
    }

    pub(crate) const fn to_view_kind(self) -> ViewKind {
        match self {
            Self::General | Self::UseCase => ViewKind::General,
            Self::Interconnection => ViewKind::Interconnection,
            Self::ActionFlow => ViewKind::ActionFlow,
            Self::StateTransition => ViewKind::StateTransition,
            Self::Sequence => ViewKind::Sequence,
            Self::Geometry => ViewKind::Geometry,
            Self::Grid | Self::Heatmap | Self::Flow | Self::Analytics => ViewKind::Grid,
            Self::Browser => ViewKind::Browser,
        }
    }

    pub(crate) const fn is_diagram_canvas(self) -> bool {
        matches!(
            self,
            Self::General
                | Self::Interconnection
                | Self::ActionFlow
                | Self::StateTransition
                | Self::Sequence
                | Self::UseCase
        )
    }

    pub(crate) fn default_direction(self) -> LayoutDirection {
        match self {
            Self::UseCase => LayoutDirection::LeftToRight,
            other => default_direction_for_view(other.to_view_kind()),
        }
    }
}
