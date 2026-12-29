//! Normative OMG SysML v2.0 §9.1 Model Interchange support:
//! - UUID v5 deterministic elementIds (`https://www.omg.org/spec/SysML/` & `KerML/`)
//! - Compact & Full JSON interchange (KerML 10.4) export and JSON -> `.sysml` import
//! - XMI 2.5.1 serialization
//! - `.kpar` project archive export & import (pure-Rust PKZIP + Deflate/Store)

use crate::prepared_standard_library;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use sysmlv2_model::full::model_to_full_json;
use sysmlv2_model::json::{library_name_map, model_to_compact_json};
use sysmlv2_model::lift::{
    complete_owning_references, document_file_name, from_compact_json_with_dialect, split_documents,
};
use sysmlv2_model::model::Model;
use sysmlv2_syntax::ast::{Dialect, MemberKind};
use sysmlv2_syntax::parser::{parse_kerml_source, parse_source};
use sysmlv2_syntax::print::print_source;
use uuid::Uuid;

#[path = "interchange_phase5.rs"]
mod phase5;
pub use phase5::{
    canonical_metamodel_schema, canonical_models_equivalent, canonical_standard_library,
    canonical_to_interchange_json, compact_json_for_lift, export_xmi_from_canonical,
    import_xmi_canonical, validate_compact_interchange_json, validate_full_interchange_json,
    validate_interchange_json, validate_normative_library_uuids, xmi_to_compact,
};

/// Computes the OMG SysML v2.0 §9.1 / KerML 9.1 normative version 5 UUID
/// for a standard library element using `NAMESPACE_URL` and the normative URL prefix.
pub fn normative_library_uuid(qualified_name: &str, is_kerml: bool) -> String {
    let prefix = if is_kerml {
        "https://www.omg.org/spec/KerML/"
    } else {
        "https://www.omg.org/spec/SysML/"
    };
    let top = qualified_name.split("::").next().unwrap_or(qualified_name);
    let top_id = Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("{prefix}{top}").as_bytes());
    if qualified_name.contains("::") {
        Uuid::new_v5(&top_id, qualified_name.as_bytes()).to_string()
    } else {
        top_id.to_string()
    }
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

/// Runs `f` on a thread whose stack is large enough for deeply nested models.
///
/// Panics from `f` resume on the calling thread.
pub fn run_with_large_stack<F, R>(f: F) -> R
where
    F: FnOnce() -> R + Send,
    R: Send,
{
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .name("syssur-interchange".to_string())
                .stack_size(16 * 1024 * 1024)
                .spawn_scoped(scope, f)
                .expect("failed to spawn the interchange thread")
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        })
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
    run_with_large_stack(|| {
        let model = build_model_with_libraries(files, external_libraries)?;
        let json = model_to_compact_json(&model);
        let canonical = validate_compact_interchange_json(&json)?;
        let normalized = phase5::canonical_to_interchange_json(&canonical, false)?;
        serde_json::to_string_pretty(&normalized).map_err(|e| format!("JSON encode error: {e}"))
    })
}

/// Exports the workspace as OMG KerML 10.4 / SysML v2 full JSON (with derived/implied relationships).
pub fn export_full_json(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    run_with_large_stack(|| {
        let model = build_model_with_libraries(files, external_libraries)?;
        let json = model_to_full_json(&model);
        let canonical = validate_full_interchange_json(&json)?;
        let normalized = phase5::canonical_to_interchange_json(&canonical, true)?;
        serde_json::to_string_pretty(&normalized).map_err(|e| format!("JSON encode error: {e}"))
    })
}

/// Imports an OMG SysML v2 compact or full JSON interchange payload back into `.sysml` files.
pub fn import_interchange_json(json_str: &str) -> Result<Vec<(String, String)>, String> {
    let supplied: Value =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid interchange JSON: {e}"))?;
    let mut val = compact_json_for_lift(&supplied)?;
    // Normalize omitted owning inverse references if needed (e.g. Flexo MMS payloads).
    complete_owning_references(&mut val)
        .map_err(|e| format!("Inconsistent element ownership in interchange JSON: {e}"))?;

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

/// Imports OMG XMI 2.5.1 and lifts it through the canonical JSON boundary.
pub fn import_interchange_xmi(xml: &str) -> Result<Vec<(String, String)>, String> {
    let compact = xmi_to_compact(xml)?;
    import_interchange_json(
        &serde_json::to_string(&compact).map_err(|error| format!("Serialize XMI JSON: {error}"))?,
    )
}

/// Exports the workspace as OMG XMI 2.5.1 carrying normative `@id` / `xmi:id` UUIDs.
pub fn export_xmi(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    let has_sysml = files
        .keys()
        .any(|name| name.to_ascii_lowercase().ends_with(".sysml"));
    let has_kerml = files
        .keys()
        .any(|name| name.to_ascii_lowercase().ends_with(".kerml"));
    if has_sysml && has_kerml {
        return Err("XMI export requires a homogeneous SysML or KerML workspace".to_string());
    }
    let metamodel_uri = if has_kerml {
        KERML_KPAR_METAMODEL
    } else {
        SYSML_KPAR_METAMODEL
    };
    let canonical = run_with_large_stack(|| -> Result<_, String> {
        let model = build_model_with_libraries(files, external_libraries)?;
        Ok(crate::canonical::from_full_json(&model_to_compact_json(
            &model,
        )))
    })?;
    phase5::export_xmi_from_canonical_for_metamodel(&canonical, metamodel_uri)
}

/// Exports the workspace as W3C RDF/Turtle (`.ttl`) with SysML v2 & OSLC-RM predicates.
pub fn export_rdf_turtle(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    run_with_large_stack(|| {
        let parsed = crate::SysmlEngine::parse_workspace_with_libraries(files, external_libraries);
        Ok(crate::rdf::export_rdf_turtle(&parsed.graph, None))
    })
}

/// Exports the workspace as W3C JSON-LD (`.jsonld`) with SysML v2 & OSLC-RM predicates.
pub fn export_json_ld(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<String, String> {
    run_with_large_stack(|| {
        let parsed = crate::SysmlEngine::parse_workspace_with_libraries(files, external_libraries);
        Ok(crate::rdf::export_json_ld(&parsed.graph, None))
    })
}

// ---------------------------------------------------------------------------
// Minimal Pure-Rust PKZIP + Deflate for `.kpar` Project Interchange Archives
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KparArchive {
    pub project_name: String,
    pub description: String,
    pub version: String,
    pub usage: Vec<Value>,
    pub created: String,
    pub metamodel: Option<String>,
    pub metadata_index: BTreeMap<String, String>,
    pub checksums: BTreeMap<String, String>,
    pub files: Vec<(String, String)>,
}

impl KparArchive {
    pub fn export(&self) -> Result<Vec<u8>, String> {
        let files: BTreeMap<_, _> = self.files.iter().cloned().collect();
        export_kpar_with_metadata(
            &self.project_name,
            &self.description,
            &self.version,
            &self.usage,
            Some(&self.created),
            &files,
            &BTreeMap::new(),
        )
    }

    pub fn canonical_model(&self) -> Result<syssur_model::CanonicalModel, String> {
        let files: BTreeMap<_, _> = self.files.iter().cloned().collect();
        Ok(crate::SysmlEngine::parse_workspace(&files).canonical)
    }
}

/// Pure-Rust FIPS 180-4 SHA-256 returning 64 lowercase hex characters (`wasm32`-safe).
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity((data.len() + 9 + 63) & !63);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    format!(
        "{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
        h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn current_utc_iso8601() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let hour = sod / 3_600;
    let minute = (sod % 3_600) / 60;
    let second = sod % 60;
    // Howard Hinnant's civil_from_days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(target_arch = "wasm32")]
fn current_utc_iso8601() -> String {
    "1970-01-01T00:00:00Z".to_string()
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
    const MAX_ARCHIVE: usize = 128 * 1024 * 1024;
    const MAX_ENTRY: usize = 64 * 1024 * 1024;
    const MAX_TOTAL: usize = 256 * 1024 * 1024;
    if bytes.len() < 22 {
        return Err("Archive is too small to be a valid .kpar ZIP".to_string());
    }
    if bytes.len() > MAX_ARCHIVE {
        return Err("KPAR archive exceeds the 128 MiB safety limit".to_string());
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
    if read_u16_le(bytes, eocd + 4)? != 0
        || read_u16_le(bytes, eocd + 6)? != 0
        || read_u16_le(bytes, eocd + 8)? != read_u16_le(bytes, eocd + 10)?
    {
        return Err("Multi-disk or ZIP64 KPAR archives are unsupported".to_string());
    }
    let total_entries = read_u16_le(bytes, eocd + 10)? as usize;
    if total_entries > 10_000 {
        return Err("KPAR archive contains too many entries".to_string());
    }
    let cd_size = read_u32_le(bytes, eocd + 12)? as usize;
    let cd_offset = read_u32_le(bytes, eocd + 16)? as usize;
    if cd_offset.checked_add(cd_size).is_none_or(|end| end > eocd) {
        return Err("Invalid ZIP central directory bounds".to_string());
    }

    let mut pos = cd_offset;
    let mut out = Vec::with_capacity(total_entries);
    let mut names = std::collections::BTreeSet::new();
    let mut total = 0usize;
    for _ in 0..total_entries {
        if read_u32_le(bytes, pos)? != 0x0201_4B50 {
            return Err("Invalid ZIP Central Directory signature".to_string());
        }
        if read_u16_le(bytes, pos + 8)? & 1 != 0 {
            return Err("Encrypted KPAR ZIP entries are unsupported".to_string());
        }
        let method = read_u16_le(bytes, pos + 10)?;
        let expected_crc = read_u32_le(bytes, pos + 16)?;
        let comp_size = read_u32_le(bytes, pos + 20)? as usize;
        let uncomp_size = read_u32_le(bytes, pos + 24)? as usize;
        let name_len = read_u16_le(bytes, pos + 28)? as usize;
        let extra_len = read_u16_le(bytes, pos + 30)? as usize;
        let comment_len = read_u16_le(bytes, pos + 32)? as usize;
        let local_off = read_u32_le(bytes, pos + 42)? as usize;

        let name_bytes = bytes
            .get(pos + 46..pos + 46 + name_len)
            .ok_or_else(|| "Truncated ZIP filename".to_string())?;
        let name = String::from_utf8_lossy(name_bytes).to_string();
        pos += 46 + name_len + extra_len + comment_len;
        if !names.insert(name.clone()) {
            return Err(format!("Duplicate ZIP entry `{name}`"));
        }

        if name.ends_with('/') {
            return Err(format!("Directory entry `{name}` is not allowed in a KPAR"));
        }
        if uncomp_size > MAX_ENTRY
            || uncomp_size
                .checked_add(total)
                .is_none_or(|value| value > MAX_TOTAL)
        {
            return Err(format!("KPAR size limit exceeded at `{name}`"));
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
                let dec = DeflateDecoder::new(compressed);
                let mut buf = Vec::new();
                dec.take((MAX_ENTRY + 1) as u64)
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("Deflate decode error for `{name}`: {e}"))?;
                if buf.len() > MAX_ENTRY {
                    return Err(format!("Expanded KPAR entry `{name}` is too large"));
                }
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
        if raw.len() != uncomp_size {
            return Err(format!("ZIP size mismatch for `{name}`"));
        }
        total += raw.len();
        out.push((name, raw));
    }
    if pos != cd_offset + cd_size {
        return Err("ZIP central directory size is inconsistent".to_string());
    }

    Ok(out)
}

const SYSML_KPAR_METAMODEL: &str = "https://www.omg.org/spec/SysML/20250201";
const KERML_KPAR_METAMODEL: &str = "https://www.omg.org/spec/KerML/20250201";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KparModelKind {
    Sysml,
    Kerml,
}

impl KparModelKind {
    fn metamodel(self) -> &'static str {
        match self {
            Self::Sysml => SYSML_KPAR_METAMODEL,
            Self::Kerml => KERML_KPAR_METAMODEL,
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Sysml => "sysml",
            Self::Kerml => "kerml",
        }
    }

    fn from_metamodel(metamodel: &str) -> Option<Self> {
        match metamodel {
            SYSML_KPAR_METAMODEL => Some(Self::Sysml),
            KERML_KPAR_METAMODEL => Some(Self::Kerml),
            _ => None,
        }
    }
}

fn kpar_model_path_kind(path: &str) -> Result<KparModelKind, String> {
    if path.is_empty()
        || path.starts_with('/')
        || path.contains('\\')
        || path
            .split('/')
            .any(|component| component.is_empty() || component == "." || component == "..")
    {
        return Err(format!("Invalid model path `{path}` in .kpar archive"));
    }
    if path.ends_with(".sysml") {
        Ok(KparModelKind::Sysml)
    } else if path.ends_with(".kerml") {
        Ok(KparModelKind::Kerml)
    } else {
        Err(format!(
            "Unsupported model file `{path}` in .kpar archive (expected .sysml or .kerml)"
        ))
    }
}

fn required_nonempty_string<'a>(
    object: &'a Map<String, Value>,
    field: &str,
    manifest: &str,
) -> Result<&'a str, String> {
    object
        .get(field)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing or invalid `{field}` in {manifest}"))
}

fn kpar_root_index(
    files: &BTreeMap<String, String>,
    kind: KparModelKind,
) -> Result<BTreeMap<String, String>, String> {
    let mut index = BTreeMap::new();
    for (path, content) in files {
        let parsed = if kind == KparModelKind::Kerml {
            parse_kerml_source(content)
        } else {
            parse_source(content)
        };
        if let Some(diagnostic) = parsed.diagnostics.first() {
            return Err(format!(
                "KPAR model file `{path}` has invalid syntax: {}",
                diagnostic.message
            ));
        }
        let mut roots = 0;
        for member in &parsed.unit.members {
            if let MemberKind::Package(package) = &member.kind {
                let aliases: Vec<_> = package
                    .id
                    .name
                    .iter()
                    .chain(package.id.short_name.iter())
                    .collect();
                if aliases.is_empty() {
                    return Err(format!("KPAR model file `{path}` has unnamed root package"));
                }
                for alias in aliases {
                    if index.insert(alias.value.clone(), path.clone()).is_some() {
                        return Err(format!("Duplicate KPAR root package `{}`", alias.value));
                    }
                }
                roots += 1;
            }
        }
        if roots == 0 {
            return Err(format!("KPAR model file `{path}` has no root package"));
        }
    }
    Ok(index)
}

/// Exports a conformant KerML 10.3 / SysML KPAR project archive.
///
/// A single archive must be homogeneous: `.sysml` files produce a normative
/// SysML archive, while `.kerml` files produce a normative KerML archive.
/// Mixing model languages or adding unsupported file types is rejected.
pub fn export_kpar(
    project_name: &str,
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    export_kpar_with_metadata(
        project_name,
        "OMG SysML/KerML project interchange archive exported by Syssur",
        "1.0.0",
        &[],
        None,
        files,
        external_libraries,
    )
}

fn export_kpar_with_metadata(
    project_name: &str,
    description: &str,
    version: &str,
    usage: &[Value],
    created: Option<&str>,
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<Vec<u8>, String> {
    if project_name.trim().is_empty() {
        return Err("Cannot export .kpar archive with an empty project name".to_string());
    }
    let mut all_sources: BTreeMap<String, String> = BTreeMap::new();
    for (name, content) in files {
        all_sources.insert(name.clone(), content.clone());
    }
    for (name, content) in external_libraries {
        all_sources
            .entry(name.clone())
            .or_insert_with(|| content.clone());
    }

    let mut model_kind: Option<KparModelKind> = None;
    for path in all_sources.keys() {
        let path_kind = kpar_model_path_kind(path)?;
        if model_kind.is_some_and(|kind| kind != path_kind) {
            return Err("A .kpar archive cannot mix .sysml and .kerml model files".to_string());
        }
        model_kind = Some(path_kind);
    }
    let model_kind =
        model_kind.ok_or_else(|| "Cannot export an empty .kpar archive".to_string())?;

    let mut checksum: BTreeMap<String, Value> = BTreeMap::new();
    for (path, content) in &all_sources {
        checksum.insert(
            path.clone(),
            serde_json::json!({
                "value": sha256_hex(content.as_bytes()),
                "algorithm": "SHA256",
            }),
        );
    }
    let index = kpar_root_index(&all_sources, model_kind)?;

    let project_json = serde_json::to_string_pretty(&serde_json::json!({
        "name": project_name,
        "description": description,
        "version": version,
        "usage": usage,
    }))
    .map_err(|e| format!("Serialize .project.json failed: {e}"))?;

    let meta_json = serde_json::to_string_pretty(&serde_json::json!({
        "index": index,
        "created": created.map(str::to_string).unwrap_or_else(current_utc_iso8601),
        "metamodel": model_kind.metamodel(),
        "checksum": checksum,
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

/// Imports a conformant SysML or KerML `.kpar` archive.
///
/// Metadata and SHA-256 checksums are mandatory. SysML archives may contain
/// only `.sysml` model files and KerML archives only `.kerml` model files.
pub fn import_kpar(bytes: &[u8]) -> Result<KparArchive, String> {
    let entries = read_zip(bytes)?;
    let mut project_raw: Option<Vec<u8>> = None;
    let mut meta_raw: Option<Vec<u8>> = None;
    let mut raw_files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen = BTreeMap::new();

    for (name, raw) in entries {
        if seen.insert(name.clone(), ()).is_some() {
            return Err(format!("Duplicate ZIP entry `{name}` in .kpar archive"));
        }
        if name == ".project.json" {
            project_raw = Some(raw);
        } else if name == ".meta.json" {
            meta_raw = Some(raw);
        } else if name == ".project.json/" || name == ".meta.json/" {
            return Err(format!("Invalid metadata entry `{name}` in .kpar archive"));
        } else {
            kpar_model_path_kind(&name)?;
            raw_files.push((name, raw));
        }
    }

    let project_raw =
        project_raw.ok_or_else(|| "Missing required .project.json in .kpar archive".to_string())?;
    let meta_raw =
        meta_raw.ok_or_else(|| "Missing required .meta.json in .kpar archive".to_string())?;
    let project: Value = serde_json::from_slice(&project_raw)
        .map_err(|e| format!("Malformed .project.json in .kpar archive: {e}"))?;
    let project = project
        .as_object()
        .ok_or_else(|| ".project.json in .kpar archive must be a JSON object".to_string())?;
    let project_name = required_nonempty_string(project, "name", ".project.json")?.to_string();
    let description =
        required_nonempty_string(project, "description", ".project.json")?.to_string();
    let version = required_nonempty_string(project, "version", ".project.json")?.to_string();
    let usage = project
        .get("usage")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing or invalid `usage` in .project.json".to_string())?
        .clone();
    for entry in &usage {
        let object = entry
            .as_object()
            .ok_or_else(|| ".project.json usage entries must be objects".to_string())?;
        let resource = required_nonempty_string(object, "resource", ".project.json usage entry")?;
        if !resource.starts_with("https://") {
            return Err("KPAR usage resource must be an absolute HTTPS URI".to_string());
        }
        required_nonempty_string(object, "versionConstraint", ".project.json usage entry")?;
    }

    let meta: Value = serde_json::from_slice(&meta_raw)
        .map_err(|e| format!("Malformed .meta.json in .kpar archive: {e}"))?;
    let meta = meta
        .as_object()
        .ok_or_else(|| ".meta.json in .kpar archive must be a JSON object".to_string())?;
    let metamodel = required_nonempty_string(meta, "metamodel", ".meta.json")?.to_string();
    let model_kind = KparModelKind::from_metamodel(&metamodel)
        .ok_or_else(|| format!("Unsupported or non-normative KPAR metamodel `{metamodel}`"))?;
    let created = required_nonempty_string(meta, "created", ".meta.json")?.to_string();

    if raw_files.is_empty() {
        return Err(format!(
            "No .{} model files found inside .kpar archive",
            model_kind.extension()
        ));
    }
    let mut raw_file_names = BTreeMap::new();
    for (name, raw) in raw_files {
        let actual_kind = kpar_model_path_kind(&name)?;
        if actual_kind != model_kind {
            return Err(format!(
                "Metamodel `{metamodel}` cannot be used with mixed or .{} model files",
                actual_kind.extension()
            ));
        }
        raw_file_names.insert(name, raw);
    }
    let source_files: BTreeMap<String, String> = raw_file_names
        .iter()
        .map(|(name, raw)| {
            String::from_utf8(raw.clone())
                .map(|text| (name.clone(), text))
                .map_err(|error| format!("Non-UTF8 model file `{name}` in .kpar: {error}"))
        })
        .collect::<Result<_, _>>()?;

    let metadata_index_object = meta
        .get("index")
        .and_then(Value::as_object)
        .ok_or_else(|| "Missing or invalid `index` in .meta.json".to_string())?;
    let mut metadata_index = BTreeMap::new();
    for (name, path_value) in metadata_index_object {
        let path = path_value
            .as_str()
            .ok_or_else(|| format!("Invalid path for index entry `{name}` in .meta.json"))?;
        if name.is_empty() {
            return Err("KPAR root index names cannot be empty".to_string());
        }
        if !raw_file_names.contains_key(path) {
            return Err(format!(
                "Index entry `{name}` references missing model file `{path}`"
            ));
        }
        metadata_index.insert(name.clone(), path.to_string());
    }
    let checksum_object = meta
        .get("checksum")
        .and_then(Value::as_object)
        .ok_or_else(|| "Missing or invalid `checksum` in .meta.json".to_string())?;
    let mut checksums = BTreeMap::new();
    for (file_path, entry) in checksum_object {
        let entry = entry
            .as_object()
            .ok_or_else(|| format!("Invalid checksum entry for `{file_path}` in .meta.json"))?;
        let algorithm = required_nonempty_string(entry, "algorithm", ".meta.json checksum entry")?;
        if !algorithm.eq_ignore_ascii_case("SHA256") && !algorithm.eq_ignore_ascii_case("SHA-256") {
            return Err(format!(
                "Unsupported checksum algorithm `{algorithm}` for `{file_path}` in .kpar archive"
            ));
        }
        let value = required_nonempty_string(entry, "value", ".meta.json checksum entry")?;
        if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(format!(
                "Invalid SHA-256 checksum for `{file_path}` in .meta.json"
            ));
        }
        if !raw_file_names.contains_key(file_path) {
            return Err(format!(
                "Checksum references missing model file `{file_path}` in .kpar archive"
            ));
        }
        checksums.insert(file_path.clone(), value.to_ascii_lowercase());
    }
    if checksums
        .keys()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>()
        != raw_file_names
            .keys()
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    {
        return Err("KPAR checksum table must contain exactly every model file".to_string());
    }

    let mut files = Vec::with_capacity(raw_file_names.len());
    for (name, raw) in raw_file_names {
        let expected_hex = checksums
            .get(&name)
            .ok_or_else(|| format!("Missing SHA-256 checksum for `{name}` in .meta.json"))?;
        let actual_hex = sha256_hex(&raw);
        if actual_hex != *expected_hex {
            return Err(format!(
                "SHA-256 checksum mismatch for `{name}` in .kpar archive (expected {expected_hex}, got {actual_hex})"
            ));
        }
        let source = source_files
            .get(&name)
            .ok_or_else(|| format!("Model file `{name}` in .kpar archive was not decoded"))?;
        files.push((name.clone(), source.clone()));
    }
    let expected_index = kpar_root_index(&source_files, model_kind)?;
    if metadata_index != expected_index {
        return Err("KPAR root index does not exactly match model roots".to_string());
    }

    Ok(KparArchive {
        project_name,
        description,
        version,
        usage,
        created,
        metamodel: Some(metamodel),
        metadata_index,
        checksums,
        files,
    })
}
