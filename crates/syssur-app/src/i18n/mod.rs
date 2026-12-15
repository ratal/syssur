//! Modular Project Fluent (`.ftl`) internationalization subsystem for `syssur-app`.
//!
//! Each supported BCP-47 locale lives under `crates/syssur-app/locales/<locale>/`
//! split by UI domain (`common.ftl`, `explorer.ftl`, `inspector.ftl`, `io.ftl`,
//! `editor.ftl`, `verification.ftl`, `ai.ftl`).

pub mod fonts;
pub mod ftl;
pub mod keys;
pub mod persist;

pub use fonts::{CjkFontManager, CjkScript};
pub use ftl::{pseudo_localize, FluentValue, FtlBundle};
pub use keys::TextKey;
pub use persist::{
    detect_system_locale, load_locale_preference, save_locale_preference, LocalePreference,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum Locale {
    #[default]
    En,
    Fr,
    De,
    Es,
    It,
    PtBr,
    Ja,
    ZhCn,
    Ko,
    Pseudo,
}

impl Locale {
    /// Production user-selectable locales (excludes dev `Pseudo`).
    pub const ALL: [Self; 9] = [
        Self::En,
        Self::Fr,
        Self::De,
        Self::Es,
        Self::It,
        Self::PtBr,
        Self::Ja,
        Self::ZhCn,
        Self::Ko,
    ];

    /// Canonical BCP-47 tag matching the directory under `locales/`.
    pub const fn bcp47(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::Fr => "fr",
            Self::De => "de",
            Self::Es => "es",
            Self::It => "it",
            Self::PtBr => "pt-BR",
            Self::Ja => "ja",
            Self::ZhCn => "zh-CN",
            Self::Ko => "ko",
            Self::Pseudo => "qps-ploc",
        }
    }

    /// Native autonym displayed in the language selector.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Fr => "Français",
            Self::De => "Deutsch",
            Self::Es => "Español",
            Self::It => "Italiano",
            Self::PtBr => "Português (Brasil)",
            Self::Ja => "日本語",
            Self::ZhCn => "简体中文",
            Self::Ko => "한국어",
            Self::Pseudo => "Pseudo (qps-ploc)",
        }
    }

    /// Script family for CJK font loading, or `None` for Latin scripts.
    pub const fn cjk_script(self) -> Option<CjkScript> {
        match self {
            Self::Ja => Some(CjkScript::Japanese),
            Self::ZhCn => Some(CjkScript::SimplifiedChinese),
            Self::Ko => Some(CjkScript::Korean),
            _ => None,
        }
    }

    /// Whether this locale requires an extended CJK font fallback beyond `egui`'s default Latin font.
    pub const fn needs_cjk_font(self) -> bool {
        self.cjk_script().is_some()
    }

    /// Dropdown label with an ASCII parenthetical fallback before CJK glyphs have loaded.
    pub const fn selector_label(self, cjk_ready: bool) -> &'static str {
        if cjk_ready {
            return self.display_name();
        }
        match self {
            Self::Ja => "日本語 (Japanese)",
            Self::ZhCn => "简体中文 (Chinese)",
            Self::Ko => "한국어 (Korean)",
            _ => self.display_name(),
        }
    }

    /// Parses a BCP-47 tag (or POSIX locale like `fr_FR.UTF-8`) with base-language fallback.
    pub fn from_bcp47(tag: &str) -> Option<Self> {
        let stripped = tag.split('.').next().unwrap_or(tag).trim();
        if stripped.is_empty() {
            return None;
        }
        let lower = stripped.replace('_', "-").to_ascii_lowercase();
        match lower.as_str() {
            "qps-ploc" | "pseudo" => return Some(Self::Pseudo),
            "en" | "en-us" | "en-gb" => return Some(Self::En),
            "fr" | "fr-fr" | "fr-ca" => return Some(Self::Fr),
            "de" | "de-de" | "de-at" | "de-ch" => return Some(Self::De),
            "es" | "es-es" | "es-mx" | "es-419" => return Some(Self::Es),
            "it" | "it-it" | "it-ch" => return Some(Self::It),
            "pt" | "pt-br" | "pt-pt" => return Some(Self::PtBr),
            "ja" | "ja-jp" => return Some(Self::Ja),
            "zh" | "zh-cn" | "zh-hans" | "zh-sg" => return Some(Self::ZhCn),
            "ko" | "ko-kr" => return Some(Self::Ko),
            _ => {}
        }
        let base = lower.split('-').next().unwrap_or("");
        match base {
            "en" => Some(Self::En),
            "fr" => Some(Self::Fr),
            "de" => Some(Self::De),
            "es" => Some(Self::Es),
            "it" => Some(Self::It),
            "pt" => Some(Self::PtBr),
            "ja" => Some(Self::Ja),
            "zh" => Some(Self::ZhCn),
            "ko" => Some(Self::Ko),
            _ => None,
        }
    }
}

struct EmbeddedLocaleSource {
    locale: Locale,
    files: &'static [(&'static str, &'static str)],
}

const EMBEDDED_LOCALES: &[EmbeddedLocaleSource] = &[
    EmbeddedLocaleSource {
        locale: Locale::En,
        files: &[
            ("common.ftl", include_str!("../../locales/en-US/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/en-US/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/en-US/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/en-US/io.ftl")),
            ("editor.ftl", include_str!("../../locales/en-US/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/en-US/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/en-US/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::Fr,
        files: &[
            ("common.ftl", include_str!("../../locales/fr/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/fr/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/fr/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/fr/io.ftl")),
            ("editor.ftl", include_str!("../../locales/fr/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/fr/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/fr/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::De,
        files: &[
            ("common.ftl", include_str!("../../locales/de/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/de/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/de/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/de/io.ftl")),
            ("editor.ftl", include_str!("../../locales/de/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/de/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/de/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::Es,
        files: &[
            ("common.ftl", include_str!("../../locales/es/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/es/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/es/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/es/io.ftl")),
            ("editor.ftl", include_str!("../../locales/es/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/es/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/es/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::It,
        files: &[
            ("common.ftl", include_str!("../../locales/it/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/it/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/it/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/it/io.ftl")),
            ("editor.ftl", include_str!("../../locales/it/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/it/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/it/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::PtBr,
        files: &[
            ("common.ftl", include_str!("../../locales/pt-BR/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/pt-BR/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/pt-BR/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/pt-BR/io.ftl")),
            ("editor.ftl", include_str!("../../locales/pt-BR/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/pt-BR/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/pt-BR/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::Ja,
        files: &[
            ("common.ftl", include_str!("../../locales/ja/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/ja/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/ja/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/ja/io.ftl")),
            ("editor.ftl", include_str!("../../locales/ja/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/ja/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/ja/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::ZhCn,
        files: &[
            ("common.ftl", include_str!("../../locales/zh-CN/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/zh-CN/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/zh-CN/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/zh-CN/io.ftl")),
            ("editor.ftl", include_str!("../../locales/zh-CN/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/zh-CN/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/zh-CN/ai.ftl")),
        ],
    },
    EmbeddedLocaleSource {
        locale: Locale::Ko,
        files: &[
            ("common.ftl", include_str!("../../locales/ko/common.ftl")),
            (
                "explorer.ftl",
                include_str!("../../locales/ko/explorer.ftl"),
            ),
            (
                "inspector.ftl",
                include_str!("../../locales/ko/inspector.ftl"),
            ),
            ("io.ftl", include_str!("../../locales/ko/io.ftl")),
            ("editor.ftl", include_str!("../../locales/ko/editor.ftl")),
            (
                "verification.ftl",
                include_str!("../../locales/ko/verification.ftl"),
            ),
            ("ai.ftl", include_str!("../../locales/ko/ai.ftl")),
        ],
    },
];

pub struct I18nCatalog {
    bundles: BTreeMap<Locale, FtlBundle>,
    static_cache: BTreeMap<Locale, Vec<String>>,
}

impl I18nCatalog {
    fn build() -> Self {
        let mut bundles = BTreeMap::new();
        for src in EMBEDDED_LOCALES {
            let mut merged = FtlBundle {
                locale: src.locale.bcp47().to_string(),
                messages: BTreeMap::new(),
                terms: BTreeMap::new(),
            };
            for (domain, content) in src.files {
                let parsed =
                    FtlBundle::parse_str(src.locale.bcp47(), content).unwrap_or_else(|e| {
                        panic!("Failed to parse {}/{domain}: {e}", src.locale.bcp47())
                    });
                merged.merge(parsed).unwrap_or_else(|e| {
                    panic!("Failed to merge {}/{domain}: {e}", src.locale.bcp47())
                });
            }
            bundles.insert(src.locale, merged);
        }

        let en_bundle = bundles
            .get(&Locale::En)
            .expect("en-US fallback bundle must be present");

        let mut static_cache = BTreeMap::new();
        for &loc in Locale::ALL.iter().chain(std::iter::once(&Locale::Pseudo)) {
            let mut entries = Vec::with_capacity(TextKey::ALL.len());
            for &key in TextKey::ALL {
                let id = key.ftl_id();
                let val = if loc == Locale::Pseudo {
                    let base = en_bundle.format(id, &[]).unwrap_or_else(|| id.to_string());
                    pseudo_localize(&base)
                } else {
                    bundles
                        .get(&loc)
                        .and_then(|b| b.format(id, &[]))
                        .or_else(|| en_bundle.format(id, &[]))
                        .unwrap_or_else(|| id.to_string())
                };
                entries.push(val);
            }
            static_cache.insert(loc, entries);
        }

        Self {
            bundles,
            static_cache,
        }
    }

    pub fn global() -> &'static Self {
        static INSTANCE: OnceLock<I18nCatalog> = OnceLock::new();
        INSTANCE.get_or_init(Self::build)
    }

    #[inline]
    pub fn get_static(&self, locale: Locale, key: TextKey) -> &str {
        self.static_cache
            .get(&locale)
            .and_then(|v| v.get(key as usize))
            .map(String::as_str)
            .unwrap_or_else(|| key.ftl_id())
    }

    pub fn format_args(
        &self,
        locale: Locale,
        msg_id: &str,
        args: &[(&str, FluentValue<'_>)],
    ) -> String {
        if locale == Locale::Pseudo {
            if let Some(en) = self.bundles.get(&Locale::En) {
                if let Some(formatted) = en.format_pseudo(msg_id, args) {
                    return formatted;
                }
            }
            return pseudo_localize(msg_id);
        }

        self.bundles
            .get(&locale)
            .and_then(|b| b.format(msg_id, args))
            .or_else(|| {
                self.bundles
                    .get(&Locale::En)
                    .and_then(|b| b.format(msg_id, args))
            })
            .unwrap_or_else(|| msg_id.to_string())
    }
}

/// Zero-allocation O(1) lookup for static UI strings.
#[inline]
pub fn tr(locale: Locale, key: TextKey) -> &'static str {
    I18nCatalog::global().get_static(locale, key)
}

/// Formats a parameterized / pluralized Fluent message ID with `locale -> en-US` fallback.
pub fn tr_args(locale: Locale, msg_id: &str, args: &[(&str, FluentValue<'_>)]) -> String {
    I18nCatalog::global().format_args(locale, msg_id, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn all_ftl_bundles_parse_without_errors_or_duplicates() {
        let catalog = I18nCatalog::global();
        for &loc in &Locale::ALL {
            assert!(
                catalog.bundles.contains_key(&loc),
                "missing parsed bundle for {loc:?}"
            );
        }
    }

    #[test]
    fn all_keys_have_non_empty_translations() {
        for &loc in Locale::ALL.iter().chain(std::iter::once(&Locale::Pseudo)) {
            for &key in TextKey::ALL {
                let s = tr(loc, key);
                assert!(!s.is_empty(), "{loc:?} missing or empty {key:?}");
            }
        }
    }

    #[test]
    fn all_locales_have_complete_key_and_variable_parity_with_en_us() {
        let catalog = I18nCatalog::global();
        let en = &catalog.bundles[&Locale::En];
        let en_ids: BTreeSet<&str> = en.message_ids().collect();

        // Every TextKey variant must exist in en-US.
        for &key in TextKey::ALL {
            assert!(
                en_ids.contains(key.ftl_id()),
                "TextKey::{key:?} maps to '{}', missing in en-US",
                key.ftl_id()
            );
        }

        // Non-English locales must match en-US keys and placeholder variables 1-for-1.
        for &loc in &Locale::ALL {
            let bundle = &catalog.bundles[&loc];
            let loc_ids: BTreeSet<&str> = bundle.message_ids().collect();
            let missing: Vec<_> = en_ids.difference(&loc_ids).copied().collect();
            let extra: Vec<_> = loc_ids.difference(&en_ids).copied().collect();
            assert!(
                missing.is_empty(),
                "Locale {loc:?} is missing Fluent keys: {missing:?}"
            );
            assert!(
                extra.is_empty(),
                "Locale {loc:?} has obsolete/extra Fluent keys: {extra:?}"
            );

            for &id in &en_ids {
                assert_eq!(
                    bundle.variables_in(id),
                    en.variables_in(id),
                    "Variable mismatch in {loc:?} for message '{id}'"
                );
            }
        }
    }

    #[test]
    fn pluralization_interpolation_fallback_bcp47_and_pseudo_work() {
        // BCP-47 parsing & POSIX locale normalization
        assert_eq!(Locale::from_bcp47("en-US"), Some(Locale::En));
        assert_eq!(Locale::from_bcp47("fr_FR.UTF-8"), Some(Locale::Fr));
        assert_eq!(Locale::from_bcp47("de-CH"), Some(Locale::De));
        assert_eq!(Locale::from_bcp47("es-MX"), Some(Locale::Es));
        assert_eq!(Locale::from_bcp47("it-IT"), Some(Locale::It));
        assert_eq!(Locale::from_bcp47("pt-BR"), Some(Locale::PtBr));
        assert_eq!(Locale::from_bcp47("pt_PT.UTF-8"), Some(Locale::PtBr));
        assert_eq!(Locale::from_bcp47("ja-JP"), Some(Locale::Ja));
        assert_eq!(Locale::from_bcp47("zh-Hans-CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::from_bcp47("zh_CN.UTF-8"), Some(Locale::ZhCn));
        assert_eq!(Locale::from_bcp47("ko-KR"), Some(Locale::Ko));
        assert_eq!(Locale::from_bcp47("qps-ploc"), Some(Locale::Pseudo));
        assert_eq!(Locale::from_bcp47("xx-UNKNOWN"), None);

        // CLDR plural rules across locales (French/Portuguese 0/1 -> one, CJK -> other)
        assert_eq!(
            tr_args(
                Locale::En,
                "status-imported-files",
                &[("count", 1usize.into())]
            ),
            "Imported 1 model file"
        );
        assert_eq!(
            tr_args(
                Locale::En,
                "status-imported-files",
                &[("count", 3usize.into())]
            ),
            "Imported 3 model files"
        );
        assert_eq!(
            tr_args(
                Locale::Fr,
                "status-imported-files",
                &[("count", 0usize.into())]
            ),
            "0 fichier modèle importé"
        );
        assert_eq!(
            tr_args(
                Locale::De,
                "status-saved-files",
                &[("count", 2usize.into()), ("target", "model/".into())]
            ),
            "2 Dateien unter model/ gespeichert"
        );
        assert_eq!(
            tr_args(
                Locale::Es,
                "status-saved-files",
                &[("count", 1usize.into()), ("target", "out.sysml".into())]
            ),
            "Se guardó 1 archivo en out.sysml"
        );
        assert_eq!(
            tr_args(
                Locale::It,
                "status-imported-files",
                &[("count", 4usize.into())]
            ),
            "Importati 4 file di modello"
        );
        assert_eq!(
            tr_args(
                Locale::PtBr,
                "status-imported-files",
                &[("count", 0usize.into())]
            ),
            "1 arquivo de modelo importado"
        );
        assert_eq!(
            tr_args(
                Locale::PtBr,
                "status-imported-files",
                &[("count", 3usize.into())]
            ),
            "3 arquivos de modelo importados"
        );
        assert_eq!(
            tr_args(
                Locale::Ja,
                "status-imported-files",
                &[("count", 2usize.into())]
            ),
            "2 個のモデルファイルをインポートしました"
        );
        assert_eq!(
            tr_args(
                Locale::ZhCn,
                "status-saved-files",
                &[("count", 2usize.into()), ("target", "demo/".into())]
            ),
            "已保存 2 个文件至 demo/"
        );
        assert_eq!(
            tr_args(
                Locale::Ko,
                "status-imported-files",
                &[("count", 5usize.into())]
            ),
            "모델 파일 5개를 가져왔습니다"
        );

        // Pseudo-localization preserves placeholder variables & transforms literal text
        assert_eq!(
            pseudo_localize("Hello { $name }"),
            "[!! Ĥêłłö { $name } !!]"
        );
        let pseudo_saved = tr_args(
            Locale::Pseudo,
            "status-saved-files",
            &[("count", 5usize.into()), ("target", "rover.sysml".into())],
        );
        assert!(pseudo_saved.starts_with("[!! "));
        assert!(pseudo_saved.contains("5"));
        assert!(pseudo_saved.contains("rover.sysml"));
        assert!(pseudo_saved.ends_with(" !!]"));

        // Partial bundle fallback: parsing a partial bundle falls back cleanly for missing IDs
        let partial = FtlBundle::parse_str("de", "project = Projekt\n").unwrap();
        assert_eq!(partial.format("project", &[]).as_deref(), Some("Projekt"));
        assert_eq!(partial.format("nonexistent-key", &[]), None);
    }
}
