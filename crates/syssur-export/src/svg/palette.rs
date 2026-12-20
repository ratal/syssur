use super::*;

#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    pub theme: ExportTheme,
    pub padding: f32,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            theme: ExportTheme::Light,
            padding: 28.0,
        }
    }
}

pub(super) struct Palette {
    pub(super) bg: &'static str,
    pub(super) node_fill: &'static str,
    pub(super) container_fill: &'static str,
    pub(super) note_fill: &'static str,
    pub(super) pkg_fill: &'static str,
    pub(super) pkg_container_fill: &'static str,
    pub(super) pkg_tab_fill: &'static str,
    pub(super) pkg_border: &'static str,
    pub(super) pkg_stereo: &'static str,
    pub(super) part_def_fill: &'static str,
    pub(super) part_def_container_fill: &'static str,
    pub(super) part_def_border: &'static str,
    pub(super) part_def_stereo: &'static str,
    pub(super) part_usage_fill: &'static str,
    pub(super) part_usage_container_fill: &'static str,
    pub(super) part_usage_border: &'static str,
    pub(super) part_usage_stereo: &'static str,
    pub(super) border: &'static str,
    pub(super) divider: &'static str,
    pub(super) title: &'static str,
    pub(super) stereo: &'static str,
    pub(super) attr_hdr: &'static str,
    pub(super) attr_txt: &'static str,
    pub(super) muted: &'static str,
    pub(super) pill_bg: &'static str,
    pub(super) pill_border: &'static str,
    pub(super) ctrl_fg: &'static str,
    pub(super) port_fill: &'static str,
    pub(super) port_conj: &'static str,
    pub(super) guard_fg: &'static str,
    pub(super) light_mode: bool,
}

pub(super) fn palette(theme: ExportTheme) -> Palette {
    match theme {
        ExportTheme::Dark => Palette {
            bg: "#14181e",
            node_fill: "#242934",
            container_fill: "#1c222c",
            note_fill: "#343226",
            pkg_fill: "#303338",
            pkg_container_fill: "#2c2f34",
            pkg_tab_fill: "#3e4248",
            pkg_border: "#8a9098",
            pkg_stereo: "#b8bec6",
            part_def_fill: "#1c304e",
            part_def_container_fill: "#182a44",
            part_def_border: "#5898e8",
            part_def_stereo: "#87c3ff",
            part_usage_fill: "#1a382a",
            part_usage_container_fill: "#163226",
            part_usage_border: "#52ba80",
            part_usage_stereo: "#84dea8",
            border: "#687892",
            divider: "#45536b",
            title: "#f0f4f8",
            stereo: "#91b9f5",
            attr_hdr: "#a5bdd8",
            attr_txt: "#c6d4e8",
            muted: "#9aa5b8",
            pill_bg: "#141a22",
            pill_border: "#414c5e",
            ctrl_fg: "#e6eef8",
            port_fill: "#4b8ce8",
            port_conj: "#eb875f",
            guard_fg: "#ffe18c",
            light_mode: false,
        },
        ExportTheme::Light => Palette {
            bg: "#ffffff",
            node_fill: "#f8fafc",
            container_fill: "#f1f5f9",
            note_fill: "#fefce8",
            pkg_fill: "#f3f4f6",
            pkg_container_fill: "#ebedf0",
            pkg_tab_fill: "#d8dce2",
            pkg_border: "#6b7280",
            pkg_stereo: "#4b5563",
            part_def_fill: "#eff6ff",
            part_def_container_fill: "#dbeafe",
            part_def_border: "#2563eb",
            part_def_stereo: "#1d4ed8",
            part_usage_fill: "#ecfdf5",
            part_usage_container_fill: "#d1fae5",
            part_usage_border: "#16a34a",
            part_usage_stereo: "#15803d",
            border: "#475569",
            divider: "#cbd5e1",
            title: "#0f172a",
            stereo: "#1d4ed8",
            attr_hdr: "#334155",
            attr_txt: "#1e293b",
            muted: "#64748b",
            pill_bg: "#ffffff",
            pill_border: "#cbd5e1",
            ctrl_fg: "#1e293b",
            port_fill: "#2563eb",
            port_conj: "#ea580c",
            guard_fg: "#92400e",
            light_mode: true,
        },
    }
}

pub(super) fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(super) fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let prefix: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}
