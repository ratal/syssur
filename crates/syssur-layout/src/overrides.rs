use crate::types::{LayoutDirection, Point2, PortPlacement, PortSide};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutOverrides {
    pub direction: Option<LayoutDirection>,
    pub aspect_ratio: Option<f32>,
    pub node_offsets: BTreeMap<String, Point2>,
    pub node_sizes: BTreeMap<String, (f32, f32)>,
    pub port_overrides: BTreeMap<(String, String), PortPlacement>,
    pub edge_waypoints: BTreeMap<String, Vec<Point2>>,
}

impl LayoutOverrides {
    pub fn is_empty_for_default(&self, default_dir: LayoutDirection) -> bool {
        let dir_diff = self.direction.is_some_and(|d| d != default_dir);
        let has_offsets = self
            .node_offsets
            .values()
            .any(|p| p.x.abs() >= 0.5 || p.y.abs() >= 0.5);
        let has_edges = self.edge_waypoints.values().any(|w| !w.is_empty());
        !dir_diff
            && !has_offsets
            && self.node_sizes.is_empty()
            && self.port_overrides.is_empty()
            && !has_edges
    }

    pub fn to_dsl(&self, default_dir: LayoutDirection) -> Option<String> {
        if self.is_empty_for_default(default_dir) {
            return None;
        }
        let dir = self.direction.unwrap_or(default_dir);
        let mut parts = Vec::new();
        parts.push("v1".to_string());
        parts.push(match dir {
            LayoutDirection::LeftToRight => "dir=LR".to_string(),
            LayoutDirection::TopToBottom => "dir=TB".to_string(),
        });

        let has_spatial = self
            .node_offsets
            .values()
            .any(|p| p.x.abs() >= 0.5 || p.y.abs() >= 0.5)
            || self.edge_waypoints.values().any(|w| !w.is_empty());
        if has_spatial {
            if let Some(ar) = self.aspect_ratio {
                let ar_clamped = ar.clamp(0.75, 2.5);
                if (ar_clamped - 1.5).abs() > 0.02 {
                    parts.push(format!("ar={ar_clamped:.2}"));
                }
            }
        }

        let mut node_keys = BTreeSet::new();
        for (k, p) in &self.node_offsets {
            if p.x.abs() >= 0.5 || p.y.abs() >= 0.5 {
                node_keys.insert(k.as_str());
            }
        }
        for k in self.node_sizes.keys() {
            node_keys.insert(k.as_str());
        }
        for key in node_keys {
            let mut item = format!("n:{}", escape_token(key));
            if let Some(p) = self
                .node_offsets
                .get(key)
                .filter(|p| p.x.abs() >= 0.5 || p.y.abs() >= 0.5)
            {
                let dx = p.x.round() as i32;
                let dy = p.y.round() as i32;
                item.push_str(&format!("@{dx},{dy}"));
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

        Some(parts.join(";"))
    }

    pub fn parse_dsl(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        let mut tokens = trimmed.split(';');
        let Some(ver) = tokens.next() else {
            return Err("Empty @DiagramLayout DSL".to_string());
        };
        if ver.trim() != "v1" {
            return Err(format!(
                "Unsupported @DiagramLayout version '{}'",
                ver.trim()
            ));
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
                    other => return Err(format!("Invalid dir '{other}' in @DiagramLayout")),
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
                        if let (Ok(dx), Ok(dy)) =
                            (xs.trim().parse::<f32>(), ys.trim().parse::<f32>())
                        {
                            out.node_offsets
                                .insert(node_key.clone(), Point2 { x: dx, y: dy });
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
