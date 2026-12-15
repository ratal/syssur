//! Normative OMG SysML v2.0 §9.1 Model Interchange support:
//! - UUID v5 deterministic elementIds (`https://www.omg.org/spec/SysML/` & `KerML/`)
//! - Compact & Full JSON interchange (KerML 10.4) export and JSON -> `.sysml` import
//! - XMI 2.5.1 serialization
//! - `.kpar` project archive export & import (pure-Rust PKZIP + Deflate/Store)

use crate::prepared_standard_library;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use sysmlv2_model::full::model_to_full_json;
use sysmlv2_model::json::{library_name_map, model_to_compact_json};
use sysmlv2_model::lift::{
    complete_owning_references, document_file_name, from_compact_json_with_dialect, split_documents,
};
use sysmlv2_model::model::Model;
use sysmlv2_syntax::ast::{Dialect, MemberKind};
use sysmlv2_syntax::parser::parse_source;
use sysmlv2_syntax::print::print_source;
use uuid::Uuid;

/// Computes the OMG SysML v2.0 §9.1 / KerML 9.1 normative version 5 UUID
/// for a standard library element using `NAMESPACE_URL` and the normative URL prefix.
pub fn normative_library_uuid(qualified_name: &str, is_kerml: bool) -> String {
    let url = if is_kerml {
        format!("https://www.omg.org/spec/KerML/{qualified_name}")
    } else {
        format!("https://www.omg.org/spec/SysML/{qualified_name}")
    };
    Uuid::new_v5(&Uuid::NAMESPACE_URL, url.as_bytes()).to_string()
}

/// Computes a deterministic version 5 UUID for any model element.
/// Standard library elements use the normative `https://www.omg.org/spec/SysML/`
/// (or `KerML/`) prefix; user model elements use `https://syssur.local/model/`.
pub fn normative_element_uuid(
    qualified_name: &str,
    is_standard_library: bool,
    is_kerml: bool,
) -> String {
    if is_standard_library {
        return normative_library_uuid(qualified_name, is_kerml);
    }
    let url = format!("https://syssur.local/model/{qualified_name}");
    Uuid::new_v5(&Uuid::NAMESPACE_URL, url.as_bytes()).to_string()
}

fn build_model_with_libraries(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<Model, String> {
    let mut model = Model::new();
    prepared_standard_library()
        .clone()
        .install(&mut model)
        .map_err(|e| format!("Failed to install standard library: {e}"))?;
    for (name, content) in external_libraries {
        model.add_library_source(name.clone(), content);
    }
    for (name, content) in files {
        model.add_source(name.clone(), content);
    }
    Ok(model)
}

pub(crate) fn run_with_large_stack<F, R>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::Builder::new()
            .name("syssur-interchange".to_string())
            .stack_size(16 * 1024 * 1024)
            .spawn(f)
            .map(|h| h.join().expect("interchange worker panicked"))
            .unwrap_or_else(|_| unreachable!("fallback impossible after FnOnce move"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        f()
    }
}

/// Exports the workspace as OMG KerML 10.4 / SysML v2 compact JSON (`@id`/`@type` element array).
pub fn export_compact_json(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let files = files.clone();
    let libs = external_libraries.clone();
    run_with_large_stack(move || {
        let model = build_model_with_libraries(&files, &libs)?;
        let json = model_to_compact_json(&model);
        serde_json::to_string_pretty(&json).map_err(|e| format!("JSON encode error: {e}"))
    })
}

/// Exports the workspace as OMG KerML 10.4 / SysML v2 full JSON (with derived/implied relationships).
pub fn export_full_json(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let files = files.clone();
    let libs = external_libraries.clone();
    run_with_large_stack(move || {
        let model = build_model_with_libraries(&files, &libs)?;
        let json = model_to_full_json(&model);
        serde_json::to_string_pretty(&json).map_err(|e| format!("JSON encode error: {e}"))
    })
}

/// Imports an OMG SysML v2 compact or full JSON interchange payload back into `.sysml` files.
pub fn import_interchange_json(json_str: &str) -> Result<Vec<(String, String)>, String> {
    let mut val: Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid interchange JSON: {e}"))?;
    // Normalize omitted owning inverse references if needed (e.g. Flexo MMS payloads).
    let _ = complete_owning_references(&mut val);

    run_with_large_stack(move || {
        let mut model = Model::new();
        prepared_standard_library()
            .clone()
            .install(&mut model)
            .map_err(|e| format!("Failed to install standard library: {e}"))?;
        let lib_names: HashMap<String, Vec<String>> = library_name_map(&model);

        let docs: Vec<(Option<String>, Value)> = if let Some(split) = split_documents(&val) {
            split
        } else {
            vec![(sysmlv2_model::lift::single_root_name(&val), val)]
        };

        let mut out = Vec::with_capacity(docs.len());
        for (idx, (root_name, doc)) in docs.into_iter().enumerate() {
            let lifted = from_compact_json_with_dialect(&doc, &lib_names, Some(Dialect::Sysml))
                .map_err(|e| format!("Failed to lift interchange JSON: {e}"))?;
            let text = print_source(&lifted.unit);
            let filename = document_file_name(root_name.as_deref(), idx, Dialect::Sysml);
            out.push((filename, text));
        }
        Ok(out)
    })
}

fn xml_escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn valid_xml_attr_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ':')
}

/// Exports the workspace as OMG XMI 2.5.1 carrying normative `@id` / `xmi:id` UUIDs.
pub fn export_xmi(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let files = files.clone();
    let libs = external_libraries.clone();
    let compact: Value = run_with_large_stack(move || -> Result<Value, String> {
        let model = build_model_with_libraries(&files, &libs)?;
        Ok(model_to_compact_json(&model))
    })?;

    let elements = compact
        .as_array()
        .ok_or_else(|| "Compact interchange did not produce a JSON array".to_string())?;

    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <xmi:XMI xmlns:xmi=\"http://www.omg.org/spec/XMI/20131001\" xmlns:sysml=\"https://www.omg.org/spec/SysML/20250201\">\n",
    );

    for elem in elements {
        let Some(obj) = elem.as_object() else {
            continue;
        };
        let ty = obj
            .get("@type")
            .and_then(Value::as_str)
            .unwrap_or("Element");
        let id = obj.get("@id").and_then(Value::as_str).unwrap_or("");
        let tag = if valid_xml_attr_name(ty) {
            format!("sysml:{ty}")
        } else {
            "sysml:Element".to_string()
        };
        xml.push_str(&format!("  <{tag} xmi:id=\"{}\"", xml_escape_attr(id)));

        let mut child_props: Vec<(&str, &Value)> = Vec::new();
        for (k, v) in obj {
            if k == "@id" || k == "@type" || !valid_xml_attr_name(k) {
                continue;
            }
            match v {
                Value::String(s) => {
                    xml.push_str(&format!(" {k}=\"{}\"", xml_escape_attr(s)));
                }
                Value::Bool(b) => {
                    xml.push_str(&format!(" {k}=\"{b}\""));
                }
                Value::Number(n) => {
                    xml.push_str(&format!(" {k}=\"{n}\""));
                }
                Value::Null => {}
                _ => child_props.push((k.as_str(), v)),
            }
        }

        if child_props.is_empty() {
            xml.push_str("/>\n");
        } else {
            xml.push_str(">\n");
            for (k, v) in child_props {
                match v {
                    Value::Object(ref_obj) => {
                        if let Some(target_id) = ref_obj.get("@id").and_then(Value::as_str) {
                            xml.push_str(&format!(
                                "    <{k} xmi:idref=\"{}\"/>\n",
                                xml_escape_attr(target_id)
                            ));
                        }
                    }
                    Value::Array(arr) => {
                        for item in arr {
                            match item {
                                Value::Object(ref_obj) => {
                                    if let Some(target_id) =
                                        ref_obj.get("@id").and_then(Value::as_str)
                                    {
                                        xml.push_str(&format!(
                                            "    <{k} xmi:idref=\"{}\"/>\n",
                                            xml_escape_attr(target_id)
                                        ));
                                    }
                                }
                                Value::String(s) => {
                                    xml.push_str(&format!(
                                        "    <{k}>{}</{k}>\n",
                                        xml_escape_attr(s)
                                    ));
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            xml.push_str(&format!("  </{tag}>\n"));
        }
    }

    xml.push_str("</xmi:XMI>\n");
    Ok(xml)
}

/// Exports the workspace as W3C RDF/Turtle (`.ttl`) with SysML v2 & OSLC-RM predicates.
pub fn export_rdf_turtle(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let files = files.clone();
    let libs = external_libraries.clone();
    run_with_large_stack(move || {
        let parsed = crate::SysmlEngine::parse_workspace_with_libraries(&files, &libs);
        Ok(crate::rdf::export_rdf_turtle(&parsed.graph, None))
    })
}

/// Exports the workspace as W3C JSON-LD (`.jsonld`) with SysML v2 & OSLC-RM predicates.
pub fn export_json_ld(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let files = files.clone();
    let libs = external_libraries.clone();
    run_with_large_stack(move || {
        let parsed = crate::SysmlEngine::parse_workspace_with_libraries(&files, &libs);
        Ok(crate::rdf::export_json_ld(&parsed.graph, None))
    })
}

// ---------------------------------------------------------------------------
// Minimal Pure-Rust PKZIP + Deflate for `.kpar` Project Interchange Archives
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KparArchive {
    pub project_name: String,
    pub metadata_index: BTreeMap<String, String>,
    pub files: Vec<(String, String)>,
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn write_zip(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    struct CentralRec<'a> {
        name: &'a str,
        crc: u32,
        comp_size: u32,
        uncomp_size: u32,
        method: u16,
        offset: u32,
    }
    let mut central = Vec::with_capacity(entries.len());

    for &(name, data) in entries {
        let crc = crc32_ieee(data);
        let uncomp_size = u32::try_from(data.len()).map_err(|_| "Zip entry too large")?;
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(data)
            .map_err(|e| format!("Deflate write failed: {e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("Deflate finish failed: {e}"))?;

        let (method, payload) = if compressed.len() < data.len() {
            (8u16, compressed)
        } else {
            (0u16, data.to_vec())
        };
        let comp_size = u32::try_from(payload.len()).map_err(|_| "Zip entry too large")?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| "Zip filename too long")?;
        let offset = u32::try_from(out.len()).map_err(|_| "Zip archive too large")?;

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&(1u16 << 11).to_le_bytes()); // UTF-8 filename flag
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&payload);

        central.push(CentralRec {
            name,
            crc,
            comp_size,
            uncomp_size,
            method,
            offset,
        });
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| "Zip archive too large")?;
    for rec in &central {
        let name_bytes = rec.name.as_bytes();
        let name_len = name_bytes.len() as u16;
        out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&(1u16 << 11).to_le_bytes()); // UTF-8
        out.extend_from_slice(&rec.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&rec.crc.to_le_bytes());
        out.extend_from_slice(&rec.comp_size.to_le_bytes());
        out.extend_from_slice(&rec.uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra
        out.extend_from_slice(&0u16.to_le_bytes()); // comment
        out.extend_from_slice(&0u16.to_le_bytes()); // disk start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&rec.offset.to_le_bytes());
        out.extend_from_slice(name_bytes);
    }

    let cd_size = u32::try_from(out.len()).map_err(|_| "Zip archive too large")? - cd_offset;
    let count = u16::try_from(central.len()).map_err(|_| "Too many zip entries")?;
    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

fn read_u16_le(bytes: &[u8], off: usize) -> Result<u16, String> {
    let slice = bytes
        .get(off..off + 2)
        .ok_or_else(|| "Unexpected EOF in zip".to_string())?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| "Unexpected EOF in zip".to_string())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub fn read_zip(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    if bytes.len() < 22 {
        return Err("Archive is too small to be a valid .kpar ZIP".to_string());
    }
    let min_off = bytes.len().saturating_sub(22 + 65535);
    let mut eocd_off = None;
    for i in (min_off..=bytes.len() - 22).rev() {
        if bytes[i..i + 4] == 0x0605_4B50u32.to_le_bytes() {
            eocd_off = Some(i);
            break;
        }
    }
    let eocd = eocd_off.ok_or_else(|| "Missing ZIP End-of-Central-Directory record".to_string())?;
    let total_entries = read_u16_le(bytes, eocd + 10)? as usize;
    let cd_offset = read_u32_le(bytes, eocd + 16)? as usize;

    let mut pos = cd_offset;
    let mut out = Vec::with_capacity(total_entries);
    for _ in 0..total_entries {
        if read_u32_le(bytes, pos)? != 0x0201_4B50 {
            return Err("Invalid ZIP Central Directory signature".to_string());
        }
        let method = read_u16_le(bytes, pos + 10)?;
        let expected_crc = read_u32_le(bytes, pos + 16)?;
        let comp_size = read_u32_le(bytes, pos + 20)? as usize;
        let name_len = read_u16_le(bytes, pos + 28)? as usize;
        let extra_len = read_u16_le(bytes, pos + 30)? as usize;
        let comment_len = read_u16_le(bytes, pos + 32)? as usize;
        let local_off = read_u32_le(bytes, pos + 42)? as usize;

        let name_bytes = bytes
            .get(pos + 46..pos + 46 + name_len)
            .ok_or_else(|| "Truncated ZIP filename".to_string())?;
        let name = String::from_utf8_lossy(name_bytes).to_string();
        pos += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }
        if read_u32_le(bytes, local_off)? != 0x0403_4B50 {
            return Err(format!("Invalid local header for `{name}`"));
        }
        let l_name_len = read_u16_le(bytes, local_off + 26)? as usize;
        let l_extra_len = read_u16_le(bytes, local_off + 28)? as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let compressed = bytes
            .get(data_start..data_start + comp_size)
            .ok_or_else(|| format!("Truncated ZIP payload for `{name}`"))?;

        let raw = match method {
            0 => compressed.to_vec(),
            8 => {
                let mut dec = DeflateDecoder::new(compressed);
                let mut buf = Vec::new();
                dec.read_to_end(&mut buf)
                    .map_err(|e| format!("Deflate decode error for `{name}`: {e}"))?;
                buf
            }
            other => {
                return Err(format!(
                    "Unsupported ZIP compression method {other} for `{name}`"
                ))
            }
        };
        if crc32_ieee(&raw) != expected_crc {
            return Err(format!("CRC-32 mismatch for `{name}`"));
        }
        out.push((name, raw));
    }

    Ok(out)
}

/// Exports the workspace as a KerML 10.3 `.kpar` archive containing
/// `.project.json`, `.meta.json`, and all `.sysml`/`.kerml` source files.
pub fn export_kpar(
    project_name: &str,
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    let mut index: BTreeMap<String, String> = BTreeMap::new();
    let mut all_sources: BTreeMap<String, String> = BTreeMap::new();
    for (name, content) in files {
        all_sources.insert(name.clone(), content.clone());
    }
    for (name, content) in external_libraries {
        all_sources
            .entry(name.clone())
            .or_insert_with(|| content.clone());
    }

    for (path, content) in &all_sources {
        let parsed = parse_source(content);
        for member in &parsed.unit.members {
            if let MemberKind::Package(pkg) = &member.kind {
                if let Some(id) = pkg.id.name.as_ref().or(pkg.id.short_name.as_ref()) {
                    index.insert(id.value.clone(), path.clone());
                }
            }
        }
    }

    let project_json = serde_json::to_string_pretty(&serde_json::json!({
        "name": project_name,
        "version": "1.0.0",
        "description": "OMG SysML v2.0 project interchange archive exported by Syssur",
        "metamodel": "https://www.omg.org/spec/SysML/20250201",
    }))
    .map_err(|e| format!("Serialize .project.json failed: {e}"))?;

    let meta_json = serde_json::to_string_pretty(&serde_json::json!({
        "index": index,
        "created": "2026-11-29T00:00:00Z",
    }))
    .map_err(|e| format!("Serialize .meta.json failed: {e}"))?;

    let mut owned_entries: Vec<(String, Vec<u8>)> = Vec::with_capacity(all_sources.len() + 2);
    owned_entries.push((".project.json".to_string(), project_json.into_bytes()));
    owned_entries.push((".meta.json".to_string(), meta_json.into_bytes()));
    for (path, content) in all_sources {
        owned_entries.push((path, content.into_bytes()));
    }

    let refs: Vec<(&str, &[u8])> = owned_entries
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    write_zip(&refs)
}

/// Imports a KerML 10.3 `.kpar` archive, returning `.project.json`, `.meta.json` index,
/// and extracted `.sysml`/`.kerml` source files.
pub fn import_kpar(bytes: &[u8]) -> Result<KparArchive, String> {
    let entries = read_zip(bytes)?;
    let mut project_name = "kpar-project".to_string();
    let mut metadata_index = BTreeMap::new();
    let mut files = Vec::new();

    for (name, raw) in entries {
        let base = name.rsplit('/').next().unwrap_or(&name);
        if base == ".project.json" {
            if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                if let Some(n) = v.get("name").and_then(Value::as_str) {
                    if !n.is_empty() {
                        project_name = n.to_string();
                    }
                }
            }
        } else if base == ".meta.json" {
            if let Ok(v) = serde_json::from_slice::<Value>(&raw) {
                if let Some(idx) = v.get("index").and_then(Value::as_object) {
                    for (k, val) in idx {
                        if let Some(s) = val.as_str() {
                            metadata_index.insert(k.clone(), s.to_string());
                        }
                    }
                }
            }
        } else if name.ends_with(".sysml") || name.ends_with(".kerml") {
            let text = String::from_utf8(raw)
                .map_err(|e| format!("Non-UTF8 model file `{name}` in .kpar: {e}"))?;
            files.push((name, text));
        }
    }

    if files.is_empty() {
        return Err("No .sysml or .kerml model files found inside .kpar archive".to_string());
    }

    Ok(KparArchive {
        project_name,
        metadata_index,
        files,
    })
}
