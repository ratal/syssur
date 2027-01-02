#![warn(missing_docs)]

use crate::types::{LayoutDirection, Point2, PortPlacement, PortSide};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// A recoverable `@DiagramLayout` parse failure.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum LayoutDslError {
    /// The DSL does not start with a version token.
    #[error("Empty @DiagramLayout DSL")]
    Empty,
    /// The version is known to the parser.
    #[error("Unsupported @DiagramLayout version '{0}'")]
    UnsupportedVersion(String),
    /// A direction token is not `LR`/`lr` or `TB`/`tb`.
    #[error("Invalid dir '{0}' in @DiagramLayout")]
    InvalidDirection(String),
}

impl From<LayoutDslError> for String {
    fn from(error: LayoutDslError) -> Self {
        error.to_string()
    }
}

/// Overrides for the two ends of an edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EdgeAnchorOverride {
    /// Source-end port placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PortPlacement>,
    /// Target-end port placement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<PortPlacement>,
}

impl EdgeAnchorOverride {
    /// Returns `true` when neither end has an override.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.source.is_none() && self.target.is_none()
    }
}

/// Complete saved layout override set serialized into the `@DiagramLayout` DSL.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutOverrides {
    /// Preferred layout direction.
    pub direction: Option<LayoutDirection>,
    /// Preferred component aspect ratio.
    pub aspect_ratio: Option<f32>,
    /// User-pinned absolute node positions.
    pub node_positions: BTreeMap<String, Point2>,
    /// User-pinned node sizes.
    pub node_sizes: BTreeMap<String, (f32, f32)>,
    /// Per-port side and offset overrides.
    pub port_overrides: BTreeMap<(String, String), PortPlacement>,
    /// Manual edge route waypoints.
    pub edge_waypoints: BTreeMap<String, Vec<Point2>>,
    /// Source/target edge anchors.
    #[serde(default)]
    pub edge_anchors: BTreeMap<String, EdgeAnchorOverride>,
}

impl LayoutOverrides {
    /// Returns `true` when this value is semantically identical to the default layout.
    #[must_use]
    pub fn is_empty_for_default(&self, default_dir: LayoutDirection) -> bool {
        let dir_diff = self.direction.is_some_and(|d| d != default_dir);
        let has_positions = !self.node_positions.is_empty();
        let has_edges = self.edge_waypoints.values().any(|w| !w.is_empty());
        let has_anchors = self.edge_anchors.values().any(|a| !a.is_empty());
        !dir_diff
            && !has_positions
            && self.node_sizes.is_empty()
            && self.port_overrides.is_empty()
            && !has_edges
            && !has_anchors
    }

    /// Serializes overrides as the versioned DSL, or `None` for default behavior.
    #[must_use]
    pub fn to_dsl(&self, default_dir: LayoutDirection) -> Option<String> {
        if self.is_empty_for_default(default_dir) {
            return None;
        }
        let dir = self.direction.unwrap_or(default_dir);
        let mut parts = Vec::new();
        parts.push("v2".to_string());
        parts.push(match dir {
            LayoutDirection::LeftToRight => "dir=LR".to_string(),
            LayoutDirection::TopToBottom => "dir=TB".to_string(),
        });

        let has_spatial = !self.node_positions.is_empty()
            || self.edge_waypoints.values().any(|w| !w.is_empty())
            || self.edge_anchors.values().any(|a| !a.is_empty());
        if has_spatial {
            if let Some(ar) = self.aspect_ratio {
                let ar_clamped = ar.clamp(0.75, 2.5);
                if (ar_clamped - 1.5).abs() > 0.02 {
                    parts.push(format!("ar={ar_clamped:.2}"));
                }
            }
        }

        let mut node_keys = BTreeSet::new();
        for k in self.node_positions.keys() {
            node_keys.insert(k.as_str());
        }
        for k in self.node_sizes.keys() {
            node_keys.insert(k.as_str());
        }
        for key in node_keys {
            let mut item = format!("n:{}", escape_token(key));
            if let Some(p) = self.node_positions.get(key) {
                let x = p.x.round() as i32;
                let y = p.y.round() as i32;
                item.push_str(&format!("@{x},{y}"));
            }
            if let Some(&(w, h)) = self.node_sizes.get(key) {
                let wi = w.round().max(1.0) as i32;
                let hi = h.round().max(1.0) as i32;
                item.push_str(&format!("[{wi}x{hi}]"));
            }
            parts.push(item);
        }

        for ((node_key, port_name), placement) in &self.port_overrides {
            let side = match placement.side {
                PortSide::Top => 'T',
                PortSide::Right => 'R',
                PortSide::Bottom => 'B',
                PortSide::Left => 'L',
            };
            let off = placement.offset.clamp(0.05, 0.95);
            parts.push(format!(
                "p:{}.{}@{side}:{off:.2}",
                escape_token(node_key),
                escape_token(port_name)
            ));
        }

        for (edge_key, wps) in &self.edge_waypoints {
            if wps.is_empty() {
                continue;
            }
            let pts: Vec<String> = wps
                .iter()
                .map(|p| format!("{},{}", p.x.round() as i32, p.y.round() as i32))
                .collect();
            parts.push(format!("e:{}={}", escape_token(edge_key), pts.join("|")));
        }

        let side_char = |s: PortSide| match s {
            PortSide::Top => 'T',
            PortSide::Right => 'R',
            PortSide::Bottom => 'B',
            PortSide::Left => 'L',
        };
        for (edge_key, anchor) in &self.edge_anchors {
            if anchor.is_empty() {
                continue;
            }
            let mut segs = Vec::new();
            if let Some(pl) = anchor.source {
                segs.push(format!(
                    "S@{}:{:.2}",
                    side_char(pl.side),
                    pl.offset.clamp(0.05, 0.95)
                ));
            }
            if let Some(pl) = anchor.target {
                segs.push(format!(
                    "D@{}:{:.2}",
                    side_char(pl.side),
                    pl.offset.clamp(0.05, 0.95)
                ));
            }
            parts.push(format!("ea:{}={}", escape_token(edge_key), segs.join("|")));
        }

        Some(parts.join(";"))
    }

    /// Parses a versioned `@DiagramLayout` DSL string.
    ///
    /// Unknown tokens and malformed optional numeric fields retain the historical tolerance;
    /// version and direction errors are classified.
    pub fn parse_dsl(raw: &str) -> Result<Self, String> {
        Self::parse_dsl_typed(raw).map_err(LayoutDslError::into)
    }

    /// Parses a DSL while retaining classifiable version/direction errors.
    pub fn parse_dsl_typed(raw: &str) -> Result<Self, LayoutDslError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        let mut tokens = trimmed.split(';');
        let Some(ver) = tokens.next() else {
            return Err(LayoutDslError::Empty);
        };
        if ver.trim() != "v2" {
            return Err(LayoutDslError::UnsupportedVersion(ver.trim().to_string()));
        }

        let mut out = Self::default();
        for tok in tokens {
            let tok = tok.trim();
            if tok.is_empty() {
                continue;
            }
            if let Some(v) = tok.strip_prefix("dir=") {
                out.direction = match v.trim() {
                    "LR" | "lr" => Some(LayoutDirection::LeftToRight),
                    "TB" | "tb" => Some(LayoutDirection::TopToBottom),
                    other => return Err(LayoutDslError::InvalidDirection(other.to_string())),
                };
            } else if let Some(v) = tok.strip_prefix("ar=") {
                if let Ok(ar) = v.trim().parse::<f32>() {
                    out.aspect_ratio = Some(ar.clamp(0.75, 2.5));
                }
            } else if let Some(rest) = tok.strip_prefix("n:") {
                let (head, size_part) = if let Some((h, s)) = rest.split_once('[') {
                    let s = s.strip_suffix(']').unwrap_or(s);
                    (h, Some(s))
                } else {
                    (rest, None)
                };
                let (esc_key, pos_part) = match head.split_once('@') {
                    Some((k, p)) => (k, Some(p)),
                    None => (head, None),
                };
                let node_key = unescape_token(esc_key);
                if let Some(pos) = pos_part {
                    if let Some((xs, ys)) = pos.split_once(',') {
                        if let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>())
                        {
                            out.node_positions.insert(node_key.clone(), Point2 { x, y });
                        }
                    }
                }
                if let Some(sz) = size_part {
                    if let Some((ws, hs)) = sz.split_once('x') {
                        if let (Ok(w), Ok(h)) = (ws.trim().parse::<f32>(), hs.trim().parse::<f32>())
                        {
                            if w > 0.0 && h > 0.0 {
                                out.node_sizes.insert(node_key, (w, h));
                            }
                        }
                    }
                }
            } else if let Some(rest) = tok.strip_prefix("p:") {
                if let Some((lhs, rhs)) = rest.split_once('@') {
                    if let Some((esc_node, esc_port)) = lhs.rsplit_once('.') {
                        if let Some((side_s, off_s)) = rhs.split_once(':') {
                            let side = match side_s.trim() {
                                "T" => Some(PortSide::Top),
                                "R" => Some(PortSide::Right),
                                "B" => Some(PortSide::Bottom),
                                "L" => Some(PortSide::Left),
                                _ => None,
                            };
                            if let (Some(side), Ok(off)) = (side, off_s.trim().parse::<f32>()) {
                                out.port_overrides.insert(
                                    (unescape_token(esc_node), unescape_token(esc_port)),
                                    PortPlacement {
                                        side,
                                        offset: off.clamp(0.05, 0.95),
                                    },
                                );
                            }
                        }
                    }
                }
            } else if let Some(rest) = tok.strip_prefix("e:") {
                if let Some((esc_key, pts_raw)) = rest.split_once('=') {
                    let mut wps = Vec::new();
                    for seg in pts_raw.split('|') {
                        if let Some((xs, ys)) = seg.split_once(',') {
                            if let (Ok(x), Ok(y)) =
                                (xs.trim().parse::<f32>(), ys.trim().parse::<f32>())
                            {
                                wps.push(Point2 { x, y });
                            }
                        }
                    }
                    if !wps.is_empty() {
                        out.edge_waypoints.insert(unescape_token(esc_key), wps);
                    }
                }
            } else if let Some(rest) = tok.strip_prefix("ea:") {
                if let Some((esc_key, spec_raw)) = rest.split_once('=') {
                    let mut entry = EdgeAnchorOverride::default();
                    for seg in spec_raw.split('|') {
                        if let Some((end_tag, rhs)) = seg.split_once('@') {
                            if let Some((side_s, off_s)) = rhs.split_once(':') {
                                let side = match side_s.trim() {
                                    "T" => Some(PortSide::Top),
                                    "R" => Some(PortSide::Right),
                                    "B" => Some(PortSide::Bottom),
                                    "L" => Some(PortSide::Left),
                                    _ => None,
                                };
                                if let (Some(side), Ok(off)) = (side, off_s.trim().parse::<f32>()) {
                                    let pl = PortPlacement {
                                        side,
                                        offset: off.clamp(0.05, 0.95),
                                    };
                                    match end_tag.trim() {
                                        "S" => entry.source = Some(pl),
                                        "D" => entry.target = Some(pl),
                                        _ => {}
                                    }
                                }
                            }
                        }
                    }
                    if !entry.is_empty() {
                        out.edge_anchors.insert(unescape_token(esc_key), entry);
                    }
                }
            }
        }
        Ok(out)
    }
}

fn escape_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        let needs_escape = matches!(
            b,
            b'%' | b';'
                | b'@'
                | b'['
                | b']'
                | b'='
                | b'|'
                | b','
                | b'"'
                | b'\\'
                | b'\n'
                | b'\r'
                | b'\t'
        );
        if needs_escape {
            out.push_str(&format!("%{b:02X}"));
        } else {
            out.push(b as char);
        }
    }
    out
}

fn unescape_token(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_errors_are_machine_classifiable() {
        let legacy: Result<LayoutOverrides, String> = LayoutOverrides::parse_dsl("v2;dir=TB");
        assert!(legacy.is_ok());
        assert_eq!(
            LayoutOverrides::parse_dsl_typed("v1;dir=TB").unwrap_err(),
            LayoutDslError::UnsupportedVersion("v1".to_string())
        );
        assert_eq!(
            LayoutOverrides::parse_dsl_typed("v2;dir=sideways").unwrap_err(),
            LayoutDslError::InvalidDirection("sideways".to_string())
        );
    }

    #[test]
    fn legacy_tolerant_numeric_parsing_is_preserved() {
        assert_eq!(
            LayoutOverrides::parse_dsl("v2;ar=bad;n:A@bad,coords[nope]").unwrap(),
            LayoutOverrides::default()
        );
    }
}
