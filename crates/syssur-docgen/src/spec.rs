//! Declarative `.syssur-doc.json` specification, 7 V-Cycle engineering presets,
//! and 14 composable document section kinds.

use crate::i18n::DocLocale;
use serde::{Deserialize, Serialize};
use syssur_export::ExportTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocOutputFormat {
    #[default]
    Docx,
    Pdf,
    Html,
    Markdown,
}

impl DocOutputFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Markdown => "md",
        }
    }

    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Docx => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            Self::Pdf => "application/pdf",
            Self::Html => "text/html; charset=utf-8",
            Self::Markdown => "text/markdown; charset=utf-8",
        }
    }

    pub fn from_str_loose(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "docx" | "word" => Some(Self::Docx),
            "pdf" => Some(Self::Pdf),
            "html" | "htm" => Some(Self::Html),
            "md" | "markdown" => Some(Self::Markdown),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocPreset {
    #[default]
    Sdd,
    Srs,
    Icd,
    VerificationReport,
    SafetyCaseIso26262,
    CyberTaraIso21434,
    FullModelBook,
}

impl DocPreset {
    pub const ALL: [Self; 7] = [
        Self::Sdd,
        Self::Srs,
        Self::Icd,
        Self::VerificationReport,
        Self::SafetyCaseIso26262,
        Self::CyberTaraIso21434,
        Self::FullModelBook,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Sdd => "sdd",
            Self::Srs => "srs",
            Self::Icd => "icd",
            Self::VerificationReport => "vv",
            Self::SafetyCaseIso26262 => "safety",
            Self::CyberTaraIso21434 => "cyber",
            Self::FullModelBook => "full",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "sdd" | "sad" | "architecture" => Some(Self::Sdd),
            "srs" | "requirements" | "req" => Some(Self::Srs),
            "icd" | "interfaces" => Some(Self::Icd),
            "vv" | "verification" | "verification-report" => Some(Self::VerificationReport),
            "safety" | "iso26262" | "safety-case" | "safety-case-iso26262" => {
                Some(Self::SafetyCaseIso26262)
            }
            "cyber" | "tara" | "iso21434" | "cyber-tara-iso21434" => Some(Self::CyberTaraIso21434),
            "full" | "model-book" | "full-model-book" => Some(Self::FullModelBook),
            _ => None,
        }
    }

    pub fn display_name(self, locale: DocLocale) -> &'static str {
        match (self, locale) {
            (Self::Sdd, DocLocale::Fr) => "SDD — Dossier d'Architecture Système",
            (Self::Srs, DocLocale::Fr) => "SRS — Spécification des Exigences & Traçabilité",
            (Self::Icd, DocLocale::Fr) => "ICD — Document de Contrôle des Interfaces",
            (Self::VerificationReport, DocLocale::Fr) => {
                "V&V — Rapport de Vérification & Contraintes"
            }
            (Self::SafetyCaseIso26262, DocLocale::Fr) => {
                "ISO 26262 — Dossier de Sûreté (HARA/FTA/FMECA)"
            }
            (Self::CyberTaraIso21434, DocLocale::Fr) => {
                "ISO 21434 — Rapport Cybersécurité (TARA/R155)"
            }
            (Self::FullModelBook, DocLocale::Fr) => "Dossier Complet du Modèle (Model Book)",

            (Self::Sdd, DocLocale::Ko) => "SDD — 시스템 아키텍처 설계서",
            (Self::Srs, DocLocale::Ko) => "SRS — 요구사항 명세서 및 추적성",
            (Self::Icd, DocLocale::Ko) => "ICD — 인터페이스 제어 문서",
            (Self::VerificationReport, DocLocale::Ko) => "V&V — 검증 및 제약 보고서",
            (Self::SafetyCaseIso26262, DocLocale::Ko) => "ISO 26262 — 기능 안전성 보고서",
            (Self::CyberTaraIso21434, DocLocale::Ko) => "ISO 21434 — 사이버보안 TARA 보고서",
            (Self::FullModelBook, DocLocale::Ko) => "전체 모델 종합 보고서 (Model Book)",

            (Self::Sdd, DocLocale::Ja) => "SDD — システムアーキテクチャ設計書",
            (Self::Srs, DocLocale::Ja) => "SRS — 要件仕様書・トレーサビリティ",
            (Self::Icd, DocLocale::Ja) => "ICD — インタフェース制御文書",
            (Self::VerificationReport, DocLocale::Ja) => "V&V — 検証・制約評価レポート",
            (Self::SafetyCaseIso26262, DocLocale::Ja) => "ISO 26262 — 機能安全ケース",
            (Self::CyberTaraIso21434, DocLocale::Ja) => "ISO 21434 — サイバーセキュリティ TARA",
            (Self::FullModelBook, DocLocale::Ja) => "モデル総合ドキュメント (Model Book)",

            (Self::Sdd, _) => "SDD — System Design & Architecture",
            (Self::Srs, _) => "SRS — Requirements & Traceability",
            (Self::Icd, _) => "ICD — Interface Control Document",
            (Self::VerificationReport, _) => "V&V — Verification & Constraints Report",
            (Self::SafetyCaseIso26262, _) => "ISO 26262 — Safety Case (HARA/FTA/FMECA)",
            (Self::CyberTaraIso21434, _) => "ISO 21434 — Cybersecurity TARA Report",
            (Self::FullModelBook, _) => "Full Model Book (All Sections)",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageSize {
    #[default]
    A4,
    Letter,
}

impl PageSize {
    /// Width and height in PDF points (1 pt = 1/72 in) for portrait orientation.
    pub fn portrait_pt(self) -> (f32, f32) {
        match self {
            Self::A4 => (595.28, 841.89),
            Self::Letter => (612.0, 792.0),
        }
    }

    /// Width and height in OOXML twips (1 twip = 1/20 pt) for portrait orientation.
    pub fn portrait_twips(self) -> (u32, u32) {
        match self {
            Self::A4 => (11906, 16838),
            Self::Letter => (12240, 15840),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PageOrientation {
    #[default]
    Portrait,
    Landscape,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageConfig {
    #[serde(default)]
    pub size: PageSize,
    #[serde(default)]
    pub orientation: PageOrientation,
    /// Page margins in millimeters.
    #[serde(default = "default_margin_mm")]
    pub margin_mm: f32,
    /// Header template supporting `{title}`, `{doc_id}`, `{version}`, `{project}`.
    #[serde(default = "default_header")]
    pub header: String,
    /// Footer template supporting `{title}`, `{doc_id}`, `{version}`, `{page}`, `{pages}`.
    #[serde(default = "default_footer")]
    pub footer: String,
}

fn default_margin_mm() -> f32 {
    20.0
}

fn default_header() -> String {
    "{doc_id} — {title}".to_string()
}

fn default_footer() -> String {
    "v{version}  |  Page {page} / {pages}".to_string()
}

impl Default for PageConfig {
    fn default() -> Self {
        Self {
            size: PageSize::A4,
            orientation: PageOrientation::Portrait,
            margin_mm: default_margin_mm(),
            header: default_header(),
            footer: default_footer(),
        }
    }
}

impl PageConfig {
    pub fn dimensions_pt(&self) -> (f32, f32) {
        let (w, h) = self.size.portrait_pt();
        match self.orientation {
            PageOrientation::Portrait => (w, h),
            PageOrientation::Landscape => (h, w),
        }
    }

    pub fn dimensions_twips(&self) -> (u32, u32) {
        let (w, h) = self.size.portrait_twips();
        match self.orientation {
            PageOrientation::Portrait => (w, h),
            PageOrientation::Landscape => (h, w),
        }
    }

    pub fn margin_pt(&self) -> f32 {
        (self.margin_mm.clamp(10.0, 40.0)) * 72.0 / 25.4
    }

    pub fn margin_twips(&self) -> u32 {
        (self.margin_pt() * 20.0).round() as u32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocTheme {
    /// Primary brand color in `#RRGGBB`.
    #[serde(default = "default_primary")]
    pub primary_color: String,
    /// Secondary accent color in `#RRGGBB`.
    #[serde(default = "default_accent")]
    pub accent_color: String,
    #[serde(default)]
    pub diagram_theme: ExportTheme,
    /// Optional path to a PNG logo file (resolved on disk by CLI or supplied as bytes in `GenerateAssets`).
    #[serde(default)]
    pub logo_path: Option<String>,
}

fn default_primary() -> String {
    "#1E3A5F".to_string()
}

fn default_accent() -> String {
    "#2E6DB4".to_string()
}

impl Default for DocTheme {
    fn default() -> Self {
        Self {
            primary_color: default_primary(),
            accent_color: default_accent(),
            diagram_theme: ExportTheme::Light,
            logo_path: None,
        }
    }
}

impl DocTheme {
    pub fn primary_rgb(&self) -> (u8, u8, u8) {
        parse_hex_rgb(&self.primary_color).unwrap_or((30, 58, 95))
    }

    pub fn accent_rgb(&self) -> (u8, u8, u8) {
        parse_hex_rgb(&self.accent_color).unwrap_or((46, 109, 180))
    }

    pub fn primary_hex_no_hash(&self) -> String {
        let (r, g, b) = self.primary_rgb();
        format!("{r:02X}{g:02X}{b:02X}")
    }

    pub fn accent_hex_no_hash(&self) -> String {
        let (r, g, b) = self.accent_rgb();
        format!("{r:02X}{g:02X}{b:02X}")
    }
}

pub fn parse_hex_rgb(raw: &str) -> Option<(u8, u8, u8)> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocScope {
    /// Empty means include all non-library packages.
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default = "default_true")]
    pub exclude_libraries: bool,
    /// Optional explicit allow-list of SysML view names to render as diagrams.
    #[serde(default)]
    pub views: Vec<String>,
    /// Optional cap on maximum diagrams rendered (None = all matching views).
    #[serde(default)]
    pub max_diagram_count: Option<usize>,
}

fn default_true() -> bool {
    true
}

impl Default for DocScope {
    fn default() -> Self {
        Self {
            packages: Vec::new(),
            exclude_libraries: true,
            views: Vec::new(),
            max_diagram_count: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SectionKind {
    CoverPage,
    TableOfContents,
    CustomMarkdown,
    ExecutiveSummary,
    Diagrams,
    ArchitectureCatalog,
    InterfaceControl,
    BehaviorCatalog,
    RequirementsTable,
    TraceabilityMatrix,
    VerificationReport,
    SafetyCaseIso26262,
    CyberTaraIso21434,
    VariabilityMbple,
}

impl SectionKind {
    pub const ALL: [Self; 14] = [
        Self::CoverPage,
        Self::TableOfContents,
        Self::CustomMarkdown,
        Self::ExecutiveSummary,
        Self::Diagrams,
        Self::ArchitectureCatalog,
        Self::InterfaceControl,
        Self::BehaviorCatalog,
        Self::RequirementsTable,
        Self::TraceabilityMatrix,
        Self::VerificationReport,
        Self::SafetyCaseIso26262,
        Self::CyberTaraIso21434,
        Self::VariabilityMbple,
    ];

    /// Stable identifier used in corporate `.docx` `{{section:<id>}}` injection placeholders.
    pub fn default_id(self) -> &'static str {
        match self {
            Self::CoverPage => "cover",
            Self::TableOfContents => "toc",
            Self::CustomMarkdown => "custom",
            Self::ExecutiveSummary => "summary",
            Self::Diagrams => "diagrams",
            Self::ArchitectureCatalog => "architecture",
            Self::InterfaceControl => "icd",
            Self::BehaviorCatalog => "behavior",
            Self::RequirementsTable => "requirements",
            Self::TraceabilityMatrix => "traceability",
            Self::VerificationReport => "verification",
            Self::SafetyCaseIso26262 => "safety",
            Self::CyberTaraIso21434 => "cyber",
            Self::VariabilityMbple => "mbple",
        }
    }

    pub fn default_title(self, locale: DocLocale) -> &'static str {
        let l = locale.labels();
        match self {
            Self::CoverPage => "Cover",
            Self::TableOfContents => l.toc,
            Self::CustomMarkdown => l.sec_custom,
            Self::ExecutiveSummary => l.sec_summary,
            Self::Diagrams => l.sec_diagrams,
            Self::ArchitectureCatalog => l.sec_architecture,
            Self::InterfaceControl => l.sec_icd,
            Self::BehaviorCatalog => l.sec_behavior,
            Self::RequirementsTable => l.sec_requirements,
            Self::TraceabilityMatrix => l.sec_traceability,
            Self::VerificationReport => l.sec_verification,
            Self::SafetyCaseIso26262 => l.sec_safety,
            Self::CyberTaraIso21434 => l.sec_cyber,
            Self::VariabilityMbple => l.sec_mbple,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionSpec {
    pub kind: SectionKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Stable anchor & corporate `.docx` placeholder key (`{{section:<id>}}`).
    #[serde(default)]
    pub id: String,
    /// Optional title override (falls back to localized default for `kind`).
    #[serde(default)]
    pub title: Option<String>,
    /// Free-form text/Markdown body for `SectionKind::CustomMarkdown`.
    #[serde(default)]
    pub body: Option<String>,
    /// Optional view-kind filter for `SectionKind::Diagrams` (e.g. `["general", "interconnection"]`).
    #[serde(default)]
    pub view_kinds: Vec<String>,
    /// Optional mission hours for FTA probability calculation (default `10000.0`).
    #[serde(default)]
    pub fta_mission_hours: Option<u32>,
}

impl SectionSpec {
    pub fn new(kind: SectionKind) -> Self {
        Self {
            kind,
            enabled: true,
            id: kind.default_id().to_string(),
            title: None,
            body: None,
            view_kinds: Vec::new(),
            fta_mission_hours: None,
        }
    }

    pub fn resolved_id(&self) -> &str {
        if self.id.trim().is_empty() {
            self.kind.default_id()
        } else {
            self.id.trim()
        }
    }

    pub fn resolved_title(&self, locale: DocLocale) -> String {
        self.title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.kind.default_title(locale).to_string())
    }
}

/// Complete declarative document specification (`.syssur-doc.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocumentSpec {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default = "default_doc_id")]
    pub doc_id: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub project_name: String,
    #[serde(default)]
    pub classification: String,
    #[serde(default)]
    pub locale: DocLocale,
    #[serde(default)]
    pub preset: DocPreset,
    #[serde(default)]
    pub page: PageConfig,
    #[serde(default)]
    pub theme: DocTheme,
    #[serde(default)]
    pub scope: DocScope,
    /// Optional path to a corporate `.docx` template (resolved on disk by CLI or passed via `GenerateAssets`).
    #[serde(default)]
    pub docx_template_path: Option<String>,
    #[serde(default)]
    pub sections: Vec<SectionSpec>,
}

fn default_doc_id() -> String {
    "DOC-001".to_string()
}

fn default_version() -> String {
    "1.0".to_string()
}

impl Default for DocumentSpec {
    fn default() -> Self {
        Self::from_preset(DocPreset::Sdd, "SysML v2 Model", DocLocale::EnUs)
    }
}

impl DocumentSpec {
    pub fn from_preset(preset: DocPreset, project_name: &str, locale: DocLocale) -> Self {
        let doc_id = match preset {
            DocPreset::Sdd => "SDD-001",
            DocPreset::Srs => "SRS-001",
            DocPreset::Icd => "ICD-001",
            DocPreset::VerificationReport => "VVR-001",
            DocPreset::SafetyCaseIso26262 => "SAF-26262-001",
            DocPreset::CyberTaraIso21434 => "CYB-21434-001",
            DocPreset::FullModelBook => "MBK-001",
        };
        let title = if project_name.trim().is_empty() {
            preset.display_name(locale).to_string()
        } else {
            format!("{} — {}", preset.display_name(locale), project_name.trim())
        };
        let footer = format!(
            "v{{version}}  |  {} {{page}} / {{pages}}",
            locale.labels().page_word
        );

        let kinds: &[SectionKind] = match preset {
            DocPreset::Sdd => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::Diagrams,
                SectionKind::ArchitectureCatalog,
                SectionKind::InterfaceControl,
                SectionKind::BehaviorCatalog,
            ],
            DocPreset::Srs => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::RequirementsTable,
                SectionKind::TraceabilityMatrix,
                SectionKind::Diagrams,
            ],
            DocPreset::Icd => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::Diagrams,
                SectionKind::InterfaceControl,
                SectionKind::ArchitectureCatalog,
            ],
            DocPreset::VerificationReport => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::VerificationReport,
                SectionKind::TraceabilityMatrix,
                SectionKind::RequirementsTable,
            ],
            DocPreset::SafetyCaseIso26262 => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::SafetyCaseIso26262,
                SectionKind::RequirementsTable,
                SectionKind::TraceabilityMatrix,
                SectionKind::Diagrams,
            ],
            DocPreset::CyberTaraIso21434 => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::CyberTaraIso21434,
                SectionKind::InterfaceControl,
                SectionKind::Diagrams,
            ],
            DocPreset::FullModelBook => &[
                SectionKind::CoverPage,
                SectionKind::TableOfContents,
                SectionKind::ExecutiveSummary,
                SectionKind::Diagrams,
                SectionKind::ArchitectureCatalog,
                SectionKind::InterfaceControl,
                SectionKind::BehaviorCatalog,
                SectionKind::RequirementsTable,
                SectionKind::TraceabilityMatrix,
                SectionKind::VerificationReport,
                SectionKind::SafetyCaseIso26262,
                SectionKind::CyberTaraIso21434,
                SectionKind::VariabilityMbple,
            ],
        };

        let mut sections: Vec<SectionSpec> = kinds.iter().copied().map(SectionSpec::new).collect();
        // Scope diagram view kinds cleanly on targeted presets
        if preset == DocPreset::Icd {
            for s in &mut sections {
                if s.kind == SectionKind::Diagrams {
                    s.view_kinds = vec!["interconnection".to_string(), "general".to_string()];
                }
            }
        } else if preset == DocPreset::Srs {
            for s in &mut sections {
                if s.kind == SectionKind::Diagrams {
                    s.view_kinds = vec!["grid".to_string(), "general".to_string()];
                }
            }
        }

        Self {
            title,
            subtitle: "SysML v2 Engineering Deliverable".to_string(),
            doc_id: doc_id.to_string(),
            version: default_version(),
            author: "Systems Engineering".to_string(),
            date: String::new(),
            project_name: project_name.to_string(),
            classification: String::new(),
            locale,
            preset,
            page: PageConfig {
                footer,
                ..PageConfig::default()
            },
            theme: DocTheme::default(),
            scope: DocScope::default(),
            docx_template_path: None,
            sections,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Spec serialization error: {e}"))
    }

    pub fn from_json(raw: &str) -> Result<Self, String> {
        serde_json::from_str(raw).map_err(|e| format!("Invalid .syssur-doc.json spec: {e}"))
    }
}
