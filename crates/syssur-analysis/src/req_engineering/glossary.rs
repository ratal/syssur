use super::*;

// ---------------------------------------------------------------------------
// Hybrid Glossary Extraction (@GlossaryTerm + Model Index)
// ---------------------------------------------------------------------------

/// Extracts all explicit `@GlossaryTerm` entries and auto-indexes model attributes.
pub fn extract_glossary(graph: &DefinitionGraph) -> Vec<GlossaryEntry> {
    let mut out = Vec::new();
    let mut seen_keys = BTreeSet::new();

    // 1. Explicit `@GlossaryTerm` annotations (highest priority)
    for ann in &graph.metadata_annotations {
        let tail = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if tail != "GlossaryTerm" {
            continue;
        }
        let term = ann
            .properties
            .get("termName")
            .or_else(|| ann.properties.get("term"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        if term.is_empty() {
            continue;
        }
        let aliases: Vec<String> = ann
            .properties
            .get("aliases")
            .map(|raw| {
                clean_value_token(raw)
                    .split([',', ';'])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let definition = ann
            .properties
            .get("termDefinition")
            .or_else(|| ann.properties.get("definition"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let binds_to = ann
            .properties
            .get("bindsTo")
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let unit = ann
            .properties
            .get("unitSymbol")
            .or_else(|| ann.properties.get("unit"))
            .map(|s| clean_value_token(s))
            .unwrap_or_default();
        let category = ann
            .properties
            .get("category")
            .map(|s| clean_value_token(s))
            .unwrap_or_else(|| "Domain".to_string());

        let key = (term.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
        if seen_keys.insert(key) {
            out.push(GlossaryEntry {
                term,
                aliases,
                definition,
                binds_to,
                unit,
                category,
                source: GlossarySource::Metadata,
                element_id: Some(ann.target.clone()),
            });
        }
    }

    // 2. Auto-indexed PartDef attributes
    for def in graph.part_defs.values() {
        if def.span.file.is_empty() {
            continue;
        }
        for attr in &def.attribute_usages {
            let human = split_camel_to_phrase(&attr.name);
            let unit = infer_unit_from_ident(&attr.name).unwrap_or_default();
            let binds_to = attr.name.clone();
            let key = (human.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
            if seen_keys.insert(key) {
                let mut aliases = Vec::new();
                if !attr.name.eq_ignore_ascii_case(&human) {
                    aliases.push(attr.name.clone());
                }
                if let Some(stem) = strip_unit_suffix_phrase(&human, &unit) {
                    if stem.len() >= 3 && !aliases.iter().any(|a| a.eq_ignore_ascii_case(&stem)) {
                        aliases.push(stem);
                    }
                }
                out.push(GlossaryEntry {
                    term: human,
                    aliases,
                    definition: format!("Attribute `{}` on part def `{}`", attr.name, def.name),
                    binds_to,
                    unit,
                    category: def.name.clone(),
                    source: GlossarySource::ModelElement,
                    element_id: Some(def.id.clone()),
                });
            }
        }
    }

    // 3. Auto-indexed requirement attributes
    for req in graph.requirements.values() {
        if req.span.file.is_empty() {
            continue;
        }
        for attr in &req.attributes {
            let human = split_camel_to_phrase(&attr.name);
            let unit = infer_unit_from_ident(&attr.name).unwrap_or_default();
            let binds_to = attr.name.clone();
            let key = (human.to_ascii_lowercase(), binds_to.to_ascii_lowercase());
            if seen_keys.insert(key) {
                let mut aliases = Vec::new();
                if !attr.name.eq_ignore_ascii_case(&human) {
                    aliases.push(attr.name.clone());
                }
                out.push(GlossaryEntry {
                    term: human,
                    aliases,
                    definition: format!("Attribute `{}` on requirement `{}`", attr.name, req.name),
                    binds_to,
                    unit,
                    category: "Requirement".to_string(),
                    source: GlossarySource::ModelElement,
                    element_id: Some(req.id.clone()),
                });
            }
        }
    }

    out.sort_by(|a, b| {
        let rank = |s: GlossarySource| match s {
            GlossarySource::Metadata => 0u8,
            GlossarySource::ModelElement => 1u8,
        };
        rank(a.source).cmp(&rank(b.source)).then_with(|| {
            a.term
                .to_ascii_lowercase()
                .cmp(&b.term.to_ascii_lowercase())
        })
    });
    out
}

pub(crate) fn split_camel_to_phrase(ident: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = ident.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
            continue;
        }
        if i > 0
            && c.is_uppercase()
            && (chars[i - 1].is_lowercase()
                || (i + 1 < chars.len()
                    && chars[i + 1].is_lowercase()
                    && chars[i - 1].is_uppercase()))
        {
            out.push(' ');
        }
        out.push(c.to_ascii_lowercase());
    }
    out.trim().to_string()
}

pub(crate) fn infer_unit_from_ident(ident: &str) -> Option<String> {
    let low = ident.to_ascii_lowercase();
    let suffixes = [
        ("kwh", "kWh"),
        ("kw", "kW"),
        ("khz", "kHz"),
        ("hz", "Hz"),
        ("ms", "ms"),
        ("km", "km"),
        ("kg", "kg"),
        ("nm", "Nm"),
        ("bar", "bar"),
        ("pct", "%"),
        ("percent", "%"),
        ("degc", "°C"),
        ("celsius", "°C"),
        ("volt", "V"),
        ("amp", "A"),
        ("watt", "W"),
        ("sec", "s"),
    ];
    for (suf, unit) in suffixes {
        if low.ends_with(suf) && low.len() > suf.len() {
            return Some(unit.to_string());
        }
    }
    None
}

pub(crate) fn strip_unit_suffix_phrase(phrase: &str, unit: &str) -> Option<String> {
    if unit.is_empty() {
        return None;
    }
    let u_low = unit.to_ascii_lowercase();
    let trimmed = phrase.trim();
    if let Some(head) = trimmed.strip_suffix(&format!(" {u_low}")) {
        let h = head.trim();
        if !h.is_empty() {
            return Some(h.to_string());
        }
    }
    None
}
