//! Pure-Rust minimal ZIP reader & writer (Store + DEFLATE via `flate2`) shared by
//! `.fmu` archives and `.xlsx` spreadsheets on both Native and WASM targets.

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use std::collections::BTreeMap;
use std::io::{Read, Write};

fn read_u16_le(bytes: &[u8], off: usize) -> Option<u16> {
    let sl = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([sl[0], sl[1]]))
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let sl = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]))
}

/// Extracts all files from a ZIP archive (`.fmu`, `.xlsx`, etc.) into an in-memory map.
/// Resource limits applied while reading an in-memory ZIP archive.
///
/// Defaults allow at most 10,000 entries, 256 MiB per expanded entry, and
/// 1 GiB of expanded data across the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipReadLimits {
    /// Maximum number of entries accepted in one archive.
    pub max_entries: usize,
    /// Maximum uncompressed size accepted for one entry, in bytes.
    pub max_entry_bytes: u64,
    /// Maximum combined uncompressed size accepted for the archive, in bytes.
    pub max_total_bytes: u64,
}

impl Default for ZipReadLimits {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_entry_bytes: 256 * 1024 * 1024,
            max_total_bytes: 1024 * 1024 * 1024,
        }
    }
}

/// Reads an archive after enforcing the supplied entry-count and expansion limits.
pub fn read_zip_entries(archive: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_zip_entries_with_limits(archive, ZipReadLimits::default())
}

/// Reads an archive using caller-selected resource limits.
pub fn read_zip_entries_with_limits(
    archive: &[u8],
    limits: ZipReadLimits,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let eocd_pos = find_eocd(archive).ok_or_else(|| {
        "Invalid ZIP archive: End-Of-Central-Directory record not found".to_string()
    })?;
    let total_entries = read_u16_le(archive, eocd_pos + 10)
        .ok_or_else(|| "Truncated ZIP EOCD entry count".to_string())?
        as usize;
    if total_entries > limits.max_entries {
        return Err(format!(
            "ZIP entry count {total_entries} exceeds limit {}",
            limits.max_entries
        ));
    }
    let cd_offset = read_u32_le(archive, eocd_pos + 16)
        .ok_or_else(|| "Truncated ZIP EOCD central directory offset".to_string())?
        as usize;

    let mut pos = cd_offset;
    let mut entries = BTreeMap::new();
    let mut total_uncompressed = 0_u64;
    for _ in 0..total_entries {
        if read_u32_le(archive, pos) != Some(0x0201_4b50) {
            return Err(format!(
                "Invalid ZIP central directory signature at offset {pos}"
            ));
        }
        let method = read_u16_le(archive, pos + 10).ok_or("Truncated ZIP method")?;
        let comp_size = read_u32_le(archive, pos + 20).ok_or("Truncated ZIP comp_size")? as usize;
        let uncompressed_size =
            read_u32_le(archive, pos + 24).ok_or("Truncated ZIP uncompressed_size")? as u64;
        if uncompressed_size > limits.max_entry_bytes {
            return Err(format!(
                "ZIP entry expands to {uncompressed_size} bytes, exceeding limit {}",
                limits.max_entry_bytes
            ));
        }
        total_uncompressed = total_uncompressed
            .checked_add(uncompressed_size)
            .ok_or_else(|| "ZIP total uncompressed size overflow".to_string())?;
        if total_uncompressed > limits.max_total_bytes {
            return Err(format!(
                "ZIP entries expand to {total_uncompressed} bytes, exceeding total limit {}",
                limits.max_total_bytes
            ));
        }
        let name_len = read_u16_le(archive, pos + 28).ok_or("Truncated ZIP name_len")? as usize;
        let extra_len = read_u16_le(archive, pos + 30).ok_or("Truncated ZIP extra_len")? as usize;
        let comment_len =
            read_u16_le(archive, pos + 32).ok_or("Truncated ZIP comment_len")? as usize;
        let lfh_offset =
            read_u32_le(archive, pos + 42).ok_or("Truncated ZIP local header offset")? as usize;

        let name_bytes = archive
            .get(pos + 46..pos + 46 + name_len)
            .ok_or("Truncated ZIP entry filename")?;
        let name = String::from_utf8_lossy(name_bytes).replace('\\', "/");
        pos += 46 + name_len + extra_len + comment_len;

        if name.ends_with('/') {
            continue;
        }
        if read_u32_le(archive, lfh_offset) != Some(0x0403_4b50) {
            return Err(format!("Invalid ZIP local file header for '{name}'"));
        }
        let l_name_len =
            read_u16_le(archive, lfh_offset + 26).ok_or("Truncated LFH name_len")? as usize;
        let l_extra_len =
            read_u16_le(archive, lfh_offset + 28).ok_or("Truncated LFH extra_len")? as usize;
        let data_start = lfh_offset + 30 + l_name_len + l_extra_len;
        let comp_slice = archive
            .get(data_start..data_start + comp_size)
            .ok_or_else(|| format!("Truncated ZIP data for '{name}'"))?;

        let raw = match method {
            0 => {
                if comp_size as u64 != uncompressed_size {
                    return Err(format!(
                        "Stored ZIP entry '{name}' has inconsistent compressed and uncompressed sizes"
                    ));
                }
                let mut buf = Vec::new();
                buf.try_reserve(comp_slice.len())
                    .map_err(|e| format!("Unable to allocate ZIP entry '{name}': {e}"))?;
                buf.extend_from_slice(comp_slice);
                buf
            }
            8 => {
                let dec = DeflateDecoder::new(comp_slice);
                let mut buf = Vec::new();
                let decode_limit = uncompressed_size
                    .saturating_add(1)
                    .min(limits.max_entry_bytes.saturating_add(1));
                let reserve_len = usize::try_from(decode_limit)
                    .map_err(|_| format!("ZIP entry '{name}' is too large for this platform"))?;
                buf.try_reserve(reserve_len)
                    .map_err(|e| format!("Unable to allocate ZIP entry '{name}': {e}"))?;
                dec.take(decode_limit)
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("DEFLATE decode failed for '{name}': {e}"))?;
                if buf.len() as u64 != uncompressed_size {
                    return Err(format!(
                        "DEFLATE size mismatch for '{name}': expected {uncompressed_size}, got {}",
                        buf.len()
                    ));
                }
                buf
            }
            other => {
                return Err(format!(
                    "Unsupported ZIP compression method {other} for '{name}'"
                ));
            }
        };
        entries.insert(name, raw);
    }
    Ok(entries)
}

fn find_eocd(data: &[u8]) -> Option<usize> {
    if data.len() < 22 {
        return None;
    }
    let min_pos = data.len().saturating_sub(65_557);
    let mut i = data.len() - 22;
    loop {
        if read_u32_le(data, i) == Some(0x0605_4b50) {
            return Some(i);
        }
        if i == min_pos {
            return None;
        }
        i -= 1;
    }
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Builds a standard DEFLATE-compressed ZIP archive from `(path, bytes)` entries.
pub fn write_zip_entries(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for &(name, data) in entries {
        let lfh_offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(data)
            .map_err(|e| format!("DEFLATE encode failed for '{name}': {e}"))?;
        let comp = enc
            .finish()
            .map_err(|e| format!("DEFLATE finish failed for '{name}': {e}"))?;
        let name_b = name.as_bytes();

        // Local File Header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes()); // DEFLATE
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(&comp);

        // Central Directory Header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&8u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&lfh_offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);

    // End of Central Directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_archives_over_entry_count_limit() {
        let archive = write_zip_entries(&[("one", b"1"), ("two", b"2")]).unwrap();
        let limits = ZipReadLimits {
            max_entries: 1,
            ..ZipReadLimits::default()
        };

        let error = read_zip_entries_with_limits(&archive, limits).unwrap_err();
        assert!(error.contains("entry count"));
    }

    #[test]
    fn rejects_entries_over_per_entry_expansion_limit() {
        let archive = write_zip_entries(&[("model", b"123")]).unwrap();
        let limits = ZipReadLimits {
            max_entry_bytes: 2,
            ..ZipReadLimits::default()
        };

        let error = read_zip_entries_with_limits(&archive, limits).unwrap_err();
        assert!(error.contains("exceeding limit"));
    }

    #[test]
    fn rejects_archives_over_total_expansion_limit() {
        let archive = write_zip_entries(&[("one", b"123"), ("two", b"456")]).unwrap();
        let limits = ZipReadLimits {
            max_total_bytes: 5,
            ..ZipReadLimits::default()
        };

        let error = read_zip_entries_with_limits(&archive, limits).unwrap_err();
        assert!(error.contains("total limit"));
    }

    #[test]
    fn bounds_deflate_output_to_declared_size() {
        let payload = vec![b'x'; 4096];
        let mut archive = write_zip_entries(&[("large", payload.as_slice())]).unwrap();
        let eocd_pos = archive.len() - 22;
        let cd_offset = read_u32_le(&archive, eocd_pos + 16).unwrap() as usize;
        archive[cd_offset + 24..cd_offset + 28].copy_from_slice(&1_u32.to_le_bytes());

        let error = read_zip_entries_with_limits(&archive, ZipReadLimits::default()).unwrap_err();
        assert!(error.contains("DEFLATE size mismatch"));
    }
}
