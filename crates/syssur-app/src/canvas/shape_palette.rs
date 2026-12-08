//! Centralized Light & Dark color tokens for SysML v2 Clause 7 diagram shapes.

use crate::ui::theme::ThemePalette;
use egui::Color32;

#[derive(Clone, Copy, Debug)]
pub(super) struct BoxStyle {
    pub(super) fill: Color32,
    pub(super) container_fill: Color32,
    pub(super) border: Color32,
    pub(super) stereo: Color32,
    pub(super) title: Color32,
    pub(super) divider: Color32,
    pub(super) meta_text: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ControlColors {
    pub(super) ink: Color32,
    pub(super) label: Color32,
    pub(super) fill: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct RequirementColors {
    pub(super) constraint_fill: Color32,
    pub(super) constraint_accent: Color32,
    pub(super) req_fill: Color32,
    pub(super) req_accent: Color32,
    pub(super) title: Color32,
    pub(super) attr: Color32,
    pub(super) doc: Color32,
    pub(super) divider: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CaseColors {
    pub(super) fill: Color32,
    pub(super) border: Color32,
    pub(super) title: Color32,
    pub(super) muted: Color32,
    pub(super) divider: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CommentColors {
    pub(super) fill: Color32,
    pub(super) ear_fill: Color32,
    pub(super) accent: Color32,
    pub(super) title: Color32,
    pub(super) attr: Color32,
    pub(super) body: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PackageColors {
    pub(super) container_fill: Color32,
    pub(super) lib_fill: Color32,
    pub(super) body_fill: Color32,
    pub(super) lib_tab_fill: Color32,
    pub(super) tab_fill: Color32,
    pub(super) member_text: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct LifelineColors {
    pub(super) fill: Color32,
    pub(super) border: Color32,
    pub(super) stem: Color32,
    pub(super) stereo: Color32,
    pub(super) title: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PartBlockColors {
    pub(super) def_container_fill: Color32,
    pub(super) def_inherited_fill: Color32,
    pub(super) def_fill: Color32,
    pub(super) usage_container_fill: Color32,
    pub(super) usage_inherited_fill: Color32,
    pub(super) usage_fill: Color32,
    pub(super) def_border: Color32,
    pub(super) usage_border: Color32,
    pub(super) redefined_border: Color32,
    pub(super) def_stereo: Color32,
    pub(super) usage_stereo: Color32,
    pub(super) subset_sub: Color32,
    pub(super) attr_text: Color32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct ShapePalette {
    pub(super) is_dark: bool,
    pub(super) control: ControlColors,
    pub(super) action: BoxStyle,
    pub(super) state: BoxStyle,
    pub(super) requirement: RequirementColors,
    pub(super) case_oval: CaseColors,
    pub(super) actor_stroke: Color32,
    pub(super) comment: CommentColors,
    pub(super) package: PackageColors,
    pub(super) generic: BoxStyle,
    pub(super) meta_section: Color32,
    pub(super) lifeline: LifelineColors,
    pub(super) part: PartBlockColors,
}

impl ShapePalette {
    pub(super) fn from_theme(theme: &ThemePalette) -> Self {
        if theme.is_dark {
            Self {
                is_dark: true,
                control: ControlColors {
                    ink: Color32::from_rgb(230, 238, 248),
                    label: Color32::from_gray(178),
                    fill: Color32::from_rgb(28, 34, 44),
                },
                action: BoxStyle {
                    fill: Color32::from_rgb(34, 52, 62),
                    container_fill: Color32::from_rgba_unmultiplied(28, 38, 48, 220),
                    border: Color32::from_rgb(92, 182, 178),
                    stereo: Color32::from_rgb(130, 210, 206),
                    title: Color32::from_rgb(225, 244, 242),
                    divider: Color32::from_rgba_unmultiplied(130, 210, 206, 80),
                    meta_text: Color32::from_rgb(190, 232, 228),
                },
                state: BoxStyle {
                    fill: Color32::from_rgb(48, 38, 70),
                    container_fill: Color32::from_rgba_unmultiplied(38, 30, 56, 220),
                    border: Color32::from_rgb(175, 135, 245),
                    stereo: Color32::from_rgb(200, 175, 250),
                    title: Color32::from_rgb(235, 225, 255),
                    divider: Color32::from_rgba_unmultiplied(185, 150, 245, 90),
                    meta_text: Color32::from_rgb(218, 200, 250),
                },
                requirement: RequirementColors {
                    constraint_fill: Color32::from_rgb(36, 44, 40),
                    constraint_accent: Color32::from_rgb(135, 215, 175),
                    req_fill: Color32::from_rgb(46, 40, 30),
                    req_accent: Color32::from_rgb(235, 185, 80),
                    title: Color32::from_gray(242),
                    attr: Color32::from_rgb(205, 222, 240),
                    doc: Color32::from_gray(195),
                    divider: Color32::from_rgba_unmultiplied(180, 180, 180, 65),
                },
                case_oval: CaseColors {
                    fill: Color32::from_rgb(38, 44, 62),
                    border: Color32::from_rgb(145, 185, 245),
                    title: Color32::from_gray(240),
                    muted: Color32::from_gray(175),
                    divider: Color32::from_rgba_unmultiplied(180, 180, 180, 65),
                },
                actor_stroke: Color32::from_rgb(175, 205, 245),
                comment: CommentColors {
                    fill: Color32::from_rgb(44, 42, 34),
                    ear_fill: Color32::from_rgb(62, 58, 45),
                    accent: Color32::from_rgb(220, 198, 128),
                    title: Color32::from_gray(238),
                    attr: Color32::from_rgb(185, 215, 235),
                    body: Color32::from_gray(225),
                },
                package: PackageColors {
                    container_fill: Color32::from_rgba_unmultiplied(44, 47, 52, 185),
                    lib_fill: Color32::from_rgb(50, 53, 60),
                    body_fill: Color32::from_rgb(48, 51, 56),
                    lib_tab_fill: Color32::from_rgb(66, 70, 78),
                    tab_fill: Color32::from_rgb(62, 66, 72),
                    member_text: Color32::from_rgb(205, 222, 240),
                },
                generic: BoxStyle {
                    fill: Color32::from_rgb(35, 39, 48),
                    container_fill: Color32::from_rgba_unmultiplied(28, 34, 44, 180),
                    border: Color32::from_rgb(125, 140, 165),
                    stereo: Color32::from_rgb(160, 185, 220),
                    title: Color32::from_gray(236),
                    divider: Color32::from_rgba_unmultiplied(160, 185, 220, 80),
                    meta_text: Color32::from_rgb(198, 212, 232),
                },
                meta_section: Color32::from_rgb(165, 185, 210),
                lifeline: LifelineColors {
                    fill: Color32::from_rgb(36, 44, 58),
                    border: Color32::from_rgb(100, 145, 190),
                    stem: Color32::from_rgb(105, 125, 155),
                    stereo: Color32::from_rgb(175, 205, 195),
                    title: Color32::from_gray(242),
                },
                part: PartBlockColors {
                    def_container_fill: Color32::from_rgba_unmultiplied(24, 42, 68, 220),
                    def_inherited_fill: Color32::from_rgb(24, 38, 60),
                    def_fill: Color32::from_rgb(28, 48, 78),
                    usage_container_fill: Color32::from_rgba_unmultiplied(22, 50, 38, 220),
                    usage_inherited_fill: Color32::from_rgb(22, 44, 34),
                    usage_fill: Color32::from_rgb(26, 56, 42),
                    def_border: Color32::from_rgb(88, 152, 232),
                    usage_border: Color32::from_rgb(82, 186, 128),
                    redefined_border: Color32::from_rgb(235, 170, 75),
                    def_stereo: Color32::from_rgb(135, 195, 255),
                    usage_stereo: Color32::from_rgb(132, 222, 168),
                    subset_sub: Color32::from_rgb(175, 200, 185),
                    attr_text: Color32::from_gray(205),
                },
            }
        } else {
            Self {
                is_dark: false,
                control: ControlColors {
                    ink: Color32::from_rgb(30, 41, 59),
                    label: theme.text_muted,
                    fill: theme.elevated_bg,
                },
                action: BoxStyle {
                    fill: Color32::from_rgb(230, 247, 245),
                    container_fill: Color32::from_rgba_unmultiplied(240, 253, 250, 235),
                    border: Color32::from_rgb(15, 118, 110),
                    stereo: Color32::from_rgb(15, 118, 110),
                    title: Color32::from_rgb(19, 78, 74),
                    divider: Color32::from_rgba_unmultiplied(15, 118, 110, 80),
                    meta_text: Color32::from_rgb(30, 41, 59),
                },
                state: BoxStyle {
                    fill: Color32::from_rgb(243, 238, 255),
                    container_fill: Color32::from_rgba_unmultiplied(248, 245, 255, 235),
                    border: Color32::from_rgb(109, 40, 217),
                    stereo: Color32::from_rgb(109, 40, 217),
                    title: Color32::from_rgb(46, 16, 101),
                    divider: Color32::from_rgba_unmultiplied(109, 40, 217, 90),
                    meta_text: Color32::from_rgb(59, 7, 100),
                },
                requirement: RequirementColors {
                    constraint_fill: Color32::from_rgb(236, 253, 245),
                    constraint_accent: Color32::from_rgb(4, 120, 87),
                    req_fill: Color32::from_rgb(255, 251, 235),
                    req_accent: Color32::from_rgb(180, 83, 9),
                    title: theme.text_primary,
                    attr: Color32::from_rgb(51, 65, 85),
                    doc: theme.text_muted,
                    divider: theme.border_hairline,
                },
                case_oval: CaseColors {
                    fill: Color32::from_rgb(239, 246, 255),
                    border: Color32::from_rgb(29, 78, 216),
                    title: theme.text_primary,
                    muted: theme.text_muted,
                    divider: theme.border_hairline,
                },
                actor_stroke: Color32::from_rgb(30, 64, 175),
                comment: CommentColors {
                    fill: Color32::from_rgb(254, 252, 232),
                    ear_fill: Color32::from_rgb(254, 240, 138),
                    accent: Color32::from_rgb(161, 98, 7),
                    title: theme.text_primary,
                    attr: Color32::from_rgb(51, 65, 85),
                    body: theme.text_primary,
                },
                package: PackageColors {
                    container_fill: Color32::from_rgba_unmultiplied(241, 245, 249, 210),
                    lib_fill: Color32::from_rgb(248, 250, 252),
                    body_fill: Color32::from_rgb(248, 250, 252),
                    lib_tab_fill: Color32::from_rgb(226, 232, 240),
                    tab_fill: Color32::from_rgb(226, 232, 240),
                    member_text: Color32::from_rgb(51, 65, 85),
                },
                generic: BoxStyle {
                    fill: Color32::from_rgb(248, 250, 252),
                    container_fill: Color32::from_rgba_unmultiplied(241, 245, 249, 215),
                    border: Color32::from_rgb(100, 116, 139),
                    stereo: theme.text_muted,
                    title: theme.text_primary,
                    divider: theme.border_hairline,
                    meta_text: Color32::from_rgb(51, 65, 85),
                },
                meta_section: theme.text_muted,
                lifeline: LifelineColors {
                    fill: Color32::from_rgb(239, 246, 255),
                    border: Color32::from_rgb(37, 99, 235),
                    stem: Color32::from_rgb(100, 116, 139),
                    stereo: Color32::from_rgb(29, 78, 216),
                    title: theme.text_primary,
                },
                part: PartBlockColors {
                    def_container_fill: Color32::from_rgba_unmultiplied(243, 248, 255, 232),
                    def_inherited_fill: Color32::from_rgb(241, 245, 249),
                    def_fill: Color32::from_rgb(239, 246, 255),
                    usage_container_fill: Color32::from_rgba_unmultiplied(242, 252, 246, 232),
                    usage_inherited_fill: Color32::from_rgb(241, 245, 249),
                    usage_fill: Color32::from_rgb(236, 253, 245),
                    def_border: Color32::from_rgb(37, 99, 235),
                    usage_border: Color32::from_rgb(21, 128, 61),
                    redefined_border: Color32::from_rgb(194, 65, 12),
                    def_stereo: Color32::from_rgb(29, 78, 216),
                    usage_stereo: Color32::from_rgb(21, 128, 61),
                    subset_sub: theme.text_muted,
                    attr_text: theme.text_primary,
                },
            }
        }
    }

    pub(super) fn package_border(self, pkg_stereo: &str, is_lib: bool) -> Color32 {
        if !self.is_dark {
            Color32::from_rgb(100, 116, 139)
        } else if pkg_stereo.contains("standard") {
            Color32::from_rgb(156, 164, 172)
        } else if is_lib {
            Color32::from_rgb(148, 154, 164)
        } else {
            Color32::from_rgb(138, 144, 152)
        }
    }

    pub(super) fn badge_colors(self, r: u8, g: u8, b: u8) -> (Color32, Color32) {
        if self.is_dark {
            (
                Color32::from_rgb(r, g, b),
                Color32::from_rgba_unmultiplied(r / 4, g / 4, b / 4, 225),
            )
        } else {
            (
                Color32::from_rgb((r / 2).max(20), (g / 2).max(20), (b / 2).max(20)),
                Color32::from_rgba_unmultiplied(255, 255, 255, 235),
            )
        }
    }
}
