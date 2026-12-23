use crate::i18n::TextKey;
use crate::ui::icons::UiIcon;
use crate::views::TabViewMode;

pub(super) struct ViewOption {
    pub(super) mode: TabViewMode,
    pub(super) icon: UiIcon,
    pub(super) title_key: TextKey,
    pub(super) desc_key: TextKey,
}

pub(super) const STRUCTURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::General,
        icon: UiIcon::ViewGeneral,
        title_key: TextKey::General,
        desc_key: TextKey::ViewDescGeneral,
    },
    ViewOption {
        mode: TabViewMode::Interconnection,
        icon: UiIcon::ViewInterconnection,
        title_key: TextKey::Interconnection,
        desc_key: TextKey::ViewDescInterconnection,
    },
    ViewOption {
        mode: TabViewMode::Geometry,
        icon: UiIcon::ViewGeometry,
        title_key: TextKey::Geometry,
        desc_key: TextKey::ViewDescGeometry,
    },
];

pub(super) const BEHAVIOURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::ActionFlow,
        icon: UiIcon::ViewActionFlow,
        title_key: TextKey::ActionFlow,
        desc_key: TextKey::ViewDescActionFlow,
    },
    ViewOption {
        mode: TabViewMode::StateTransition,
        icon: UiIcon::ViewState,
        title_key: TextKey::StateTransition,
        desc_key: TextKey::ViewDescStateTransition,
    },
    ViewOption {
        mode: TabViewMode::Sequence,
        icon: UiIcon::ViewSequence,
        title_key: TextKey::Sequence,
        desc_key: TextKey::ViewDescSequence,
    },
    ViewOption {
        mode: TabViewMode::UseCase,
        icon: UiIcon::ViewUseCase,
        title_key: TextKey::UseCase,
        desc_key: TextKey::ViewDescUseCase,
    },
];

pub(super) const INSIGHT_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::Grid,
        icon: UiIcon::ViewGrid,
        title_key: TextKey::Grid,
        desc_key: TextKey::ViewDescGrid,
    },
    ViewOption {
        mode: TabViewMode::Heatmap,
        icon: UiIcon::ViewHeatmap,
        title_key: TextKey::Heatmap,
        desc_key: TextKey::ViewDescHeatmap,
    },
    ViewOption {
        mode: TabViewMode::Flow,
        icon: UiIcon::ViewFlow,
        title_key: TextKey::Flow,
        desc_key: TextKey::ViewDescFlow,
    },
    ViewOption {
        mode: TabViewMode::Analytics,
        icon: UiIcon::ViewAnalytics,
        title_key: TextKey::Analytics,
        desc_key: TextKey::ViewDescAnalytics,
    },
];

pub(super) fn view_mode_meta(mode: TabViewMode) -> (UiIcon, TextKey) {
    for opt in STRUCTURAL_OPTIONS
        .iter()
        .chain(BEHAVIOURAL_OPTIONS.iter())
        .chain(INSIGHT_OPTIONS.iter())
    {
        if opt.mode == mode {
            return (opt.icon, opt.title_key);
        }
    }
    (UiIcon::Explorer, TextKey::Browser)
}
