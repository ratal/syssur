use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use syssur_model::MetadataAnnotation;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AlmError {
    #[error("ALM configuration error: {0}")]
    Config(String),
    #[error("ALM transport error: {0}")]
    Transport(String),
    #[error("ALM API error (HTTP {status}): {message}")]
    HttpStatus { status: u16, message: String },
    #[error("ALM payload parse error: {0}")]
    Parse(String),
    #[error("ALM I/O error: {0}")]
    Io(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AlmProviderKind {
    #[default]
    Codebeamer,
    ReqIf,
    Oslc,
}

impl AlmProviderKind {
    pub const ALL: &'static [Self] = &[Self::Codebeamer, Self::Oslc, Self::ReqIf];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codebeamer => "codebeamer",
            Self::ReqIf => "reqif",
            Self::Oslc => "oslc",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codebeamer => "Codebeamer (REST v3)",
            Self::ReqIf => "ReqIF (.reqif / .reqifz)",
            Self::Oslc => "OSLC-RM (RDF)",
        }
    }

    pub fn from_str_tolerant(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.contains("reqif") {
            Self::ReqIf
        } else if lower.contains("oslc") {
            Self::Oslc
        } else {
            Self::Codebeamer
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum AlmItemKind {
    #[default]
    Requirement,
    Constraint,
}

impl AlmItemKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Requirement => "Requirement",
            Self::Constraint => "Constraint",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AlmTraceKind {
    Satisfy,
    Verify,
    Derive,
    Refine,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmTraceRef {
    pub kind: AlmTraceKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_external_id: Option<String>,
    pub target_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AlmRecord {
    pub external_id: String,
    #[serde(default)]
    pub tracker_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub kind: AlmItemKind,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub require_constraints: Vec<String>,
    #[serde(default)]
    pub assume_constraints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraint_expr: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_external_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub traces: Vec<AlmTraceRef>,
    #[serde(default)]
    pub extra_fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmTrackerInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default)]
    pub item_kind_hint: AlmItemKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlmFieldInfo {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_rest_name: Option<String>,
    #[serde(default)]
    pub field_type: String,
    #[serde(default)]
    pub custom: bool,
    #[serde(default)]
    pub mandatory: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AlmItemMeta {
    pub provider: String,
    pub tracker: String,
    pub id: String,
    pub version: String,
    pub url: String,
    pub status: String,
    pub sync_hash: String,
}

pub(crate) fn strip_outer_quotes(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        t.to_string()
    }
}

pub(crate) fn escape_sysml_string(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace(['\r', '\n'], " ")
}

impl AlmItemMeta {
    pub fn from_annotation(ann: &MetadataAnnotation) -> Option<Self> {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AlmItem") {
            return None;
        }
        let prop = |k: &str| {
            ann.properties
                .get(k)
                .map(|v| strip_outer_quotes(v))
                .unwrap_or_default()
        };
        Some(Self {
            provider: prop("provider"),
            tracker: prop("tracker"),
            id: prop("id"),
            version: prop("version"),
            url: prop("url"),
            status: prop("status"),
            sync_hash: prop("syncHash"),
        })
    }

    pub fn to_sysml_block(&self, indent: &str) -> String {
        format!(
            "{indent}@AlmItem {{\n\
             {indent}    provider = \"{}\";\n\
             {indent}    tracker = \"{}\";\n\
             {indent}    id = \"{}\";\n\
             {indent}    version = \"{}\";\n\
             {indent}    url = \"{}\";\n\
             {indent}    status = \"{}\";\n\
             {indent}    syncHash = \"{}\";\n\
             {indent}}}",
            escape_sysml_string(&self.provider),
            escape_sysml_string(&self.tracker),
            escape_sysml_string(&self.id),
            escape_sysml_string(&self.version),
            escape_sysml_string(&self.url),
            escape_sysml_string(&self.status),
            escape_sysml_string(&self.sync_hash),
        )
    }
}

/// Computes a deterministic 64-bit FNV-1a digest over the canonical synced payload fields
/// of an `AlmRecord` so 3-way conflict detection works identically across desktop and WASM.
pub fn compute_sync_hash(rec: &AlmRecord) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |s: &str| {
        for &b in s.trim().as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= 0x1f;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };

    feed(rec.kind.display_name());
    feed(rec.key.as_deref().unwrap_or(""));
    feed(&rec.title);
    feed(&rec.description);
    for c in &rec.require_constraints {
        feed(c);
    }
    feed("---");
    for c in &rec.assume_constraints {
        feed(c);
    }
    feed(rec.constraint_expr.as_deref().unwrap_or(""));
    feed(rec.status.as_deref().unwrap_or(""));
    format!("{h:016x}")
}
