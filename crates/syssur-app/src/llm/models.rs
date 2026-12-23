#[cfg(any(not(target_arch = "wasm32"), test))]
use super::cli_agent::strip_ansi;
use serde_json::Value;
use std::collections::HashSet;

fn push_unique_model(out: &mut Vec<String>, seen: &mut HashSet<String>, raw: &str) {
    let clean = raw.trim().trim_start_matches("models/").trim();
    if clean.is_empty() {
        return;
    }
    let clean = clean.to_string();
    if seen.insert(clean.clone()) {
        out.push(clean);
    }
}

pub fn parse_ollama_tags_json(body: &str) -> Vec<String> {
    parse_model_json_array(body, "models", "name")
}

pub fn parse_openai_models_json(body: &str) -> Vec<String> {
    parse_model_json_array(body, "data", "id")
}

fn parse_model_json_array(body: &str, collection: &str, field: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value.get(collection).and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        if let Some(id) = item.get(field).and_then(Value::as_str) {
            push_unique_model(&mut out, &mut seen, id);
        }
    }
    out
}

pub fn parse_gemini_api_models_json(body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(items) = value.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        let supports_generation = item
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            .is_none_or(|methods| {
                methods.is_empty()
                    || methods
                        .iter()
                        .any(|method| method.as_str() == Some("generateContent"))
            });
        if !supports_generation {
            continue;
        }
        if let Some(id) = item
            .get("name")
            .or_else(|| item.get("id"))
            .and_then(Value::as_str)
        {
            push_unique_model(&mut out, &mut seen, id);
        }
    }
    out
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_copilot_help_models(raw: &str) -> Vec<String> {
    let clean = strip_ansi(raw);
    let mut block = String::new();
    let mut in_model_option = false;

    for line in clean.lines() {
        let trimmed = line.trim();
        if !in_model_option {
            if trimmed.starts_with("--model")
                || trimmed.contains("--model ")
                || trimmed.contains("--model=")
                || trimmed.contains("--model<")
            {
                in_model_option = true;
                block.push_str(trimmed);
                block.push(' ');
            }
        } else {
            if trimmed.is_empty() || trimmed.starts_with('-') {
                break;
            }
            block.push_str(trimmed);
            block.push(' ');
        }
    }

    if block.is_empty() {
        return Vec::new();
    }

    let Some(choices_start) = block.char_indices().find_map(|(index, _)| {
        block[index..]
            .get(.."(choices:".len())
            .filter(|candidate| candidate.eq_ignore_ascii_case("(choices:"))
            .map(|_| index + "(choices:".len())
    }) else {
        return Vec::new();
    };
    let remaining = &block[choices_start..];
    let Some(close_index) = remaining.find(')') else {
        return Vec::new();
    };

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in remaining[..close_index].split([',', '|']) {
        let token = item
            .trim()
            .trim_matches(|character: char| matches!(character, '"' | '\'' | '`'))
            .trim();
        push_unique_model(&mut out, &mut seen, token);
    }
    out
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_cli_models_output(raw: &str) -> Vec<String> {
    let clean = strip_ansi(raw);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    if let Some(start) = trimmed.find(['[', '{']) {
        if let Ok(value) = serde_json::from_str::<Value>(&trimmed[start..]) {
            let items = value
                .as_array()
                .or_else(|| value.get("models").and_then(Value::as_array))
                .or_else(|| value.get("data").and_then(Value::as_array));
            if let Some(items) = items {
                let mut out = Vec::new();
                let mut seen = HashSet::new();
                for item in items {
                    let id = item.as_str().or_else(|| {
                        item.get("id")
                            .or_else(|| item.get("name"))
                            .or_else(|| item.get("model"))
                            .and_then(Value::as_str)
                    });
                    if let Some(id) = id {
                        push_unique_model(&mut out, &mut seen, id);
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
        }
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with("Usage:")
            || line.starts_with("Available ")
            || line.starts_with("ERROR:")
            || line.starts_with("Failed")
            || line.starts_with("Error:")
            || line.starts_with("Wraps:")
            || line.starts_with("at ")
            || line.starts_with('|')
            || line.starts_with("---")
            || line.starts_with("===")
            || line.starts_with("NAME")
            || line.starts_with("MODEL")
            || line.starts_with("ID ")
        {
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.len() >= 5
            && matches!(bytes[0], b'I' | b'W' | b'E' | b'F')
            && bytes[1..5].iter().all(u8::is_ascii_digit)
        {
            continue;
        }
        let stripped = line
            .trim_start_matches(['-', '*', '•', '●', '✓', '>', ' '])
            .trim();
        let Some(token) = stripped.split_whitespace().next() else {
            continue;
        };
        let token =
            token.trim_matches(|character: char| matches!(character, ',' | ';' | '"' | '\'' | '`'));
        let lower = token.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "name" | "model" | "models" | "id" | "alias" | "tier" | "status" | "description"
        ) {
            continue;
        }
        let looks_like_model = token.len() >= 3
            && token.len() <= 80
            && token.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b':' | b'/')
            })
            && token.bytes().any(|byte| byte.is_ascii_alphabetic())
            && token
                .bytes()
                .any(|byte| matches!(byte, b'-' | b'.' | b':') || byte.is_ascii_digit())
            && !token.starts_with('/')
            && !token.contains("://")
            && !lower.ends_with(".rs")
            && !lower.ends_with(".py")
            && !lower.ends_with(".ts")
            && !lower.ends_with(".tsx")
            && !lower.ends_with(".js")
            && !lower.ends_with(".go")
            && !lower.ends_with(".json")
            && !lower.ends_with(".tmp");
        if looks_like_model {
            push_unique_model(&mut out, &mut seen, token);
        }
    }
    out
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_vscode_copilot_models(raw: &str) -> Vec<String> {
    const MARKER: &str = "availableModels=\"";
    for line in raw.lines().rev() {
        let Some((_, remaining)) = line.split_once(MARKER) else {
            continue;
        };
        let Some((models, _)) = remaining.split_once('"') else {
            continue;
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for model in models.split(',') {
            let Some(id) = model.trim().strip_prefix("copilot/") else {
                continue;
            };
            push_unique_model(&mut out, &mut seen, id);
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::parse_vscode_copilot_models;

    #[test]
    fn parses_live_vscode_model_ids_from_latest_non_empty_entry() {
        let raw = concat!(
            "2026-12-23 [ChatModelSelection] availableModels=\"copilot/auto,copilot/mai-code-2,copilot/gpt-6.3-astra,other/not-copilot\" selection=\"apply\"\n",
            "2026-12-23 [ChatModelSelection] availableModels=\"\" selection=\"pending\"\n",
        );

        assert_eq!(
            parse_vscode_copilot_models(raw),
            ["auto", "mai-code-2", "gpt-6.3-astra"]
        );
    }
}
