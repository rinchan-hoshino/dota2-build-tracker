//! Pure-Rust PE64 header validation, DirectX Bytecode (`DXBC`) container parser,
//! and embedded shader integrity checks shared by `--self-test` and `xtask`.
//!
//! Keep this module strictly free of channel-specific update URLs or private domains
//! so linking it into `dbt.exe` never pollutes `.rdata` across release channels.

use std::hint::black_box;

/// Minimum number of distinct embedded DXBC shader containers expected in a healthy
/// `gpui_renderer_d3d11` Windows release binary (16 HLSL stages, 2 identical VS stages
/// merged by LTO -> 15 unique blobs, threshold >= 14).
pub const MIN_EMBEDDED_DXBC_SHADERS: usize = 14;

/// Minimum and maximum plausible size for a single compiled HLSL DXBC container.
const MIN_DXBC_BYTES: usize = 64;
const MAX_DXBC_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DxbcShaderStage {
    Pixel,
    Vertex,
    Other(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DxbcBlob<'a> {
    pub offset: usize,
    pub bytes: &'a [u8],
    pub stage: DxbcShaderStage,
}

/// Validate that `bytes` begins with a well-formed Windows PE64 (`AMD64`, `PE32+`) header.
pub fn validate_pe64_header(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 0x40 {
        return Err(format!(
            "binary too small for DOS header ({} bytes)",
            bytes.len()
        ));
    }
    if &bytes[0..2] != b"MZ" {
        return Err("missing PE DOS MZ magic".into());
    }
    let pe_offset = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    if pe_offset < 0x40 || pe_offset + 26 > bytes.len() {
        return Err(format!(
            "invalid e_lfanew PE header offset 0x{pe_offset:x} (file len {})",
            bytes.len()
        ));
    }
    if &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return Err(format!("missing PE\\0\\0 signature at 0x{pe_offset:x}"));
    }
    let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
    if machine != 0x8664 {
        return Err(format!(
            "unexpected COFF machine 0x{machine:04x} (expected AMD64 0x8664)"
        ));
    }
    let opt_magic = u16::from_le_bytes([bytes[pe_offset + 24], bytes[pe_offset + 25]]);
    if opt_magic != 0x020B {
        return Err(format!(
            "unexpected PE optional header magic 0x{opt_magic:04x} (expected PE32+ 0x020B)"
        ));
    }
    Ok(())
}

/// Fast subslice search without extra crate dependencies.
pub fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    if needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0];
    let last_start = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last_start {
        if let Some(rel) = haystack[i..=last_start].iter().position(|&b| b == first) {
            let pos = i + rel;
            if &haystack[pos..pos + needle.len()] == needle {
                return Some(pos);
            }
            i = pos + 1;
        } else {
            break;
        }
    }
    None
}

pub fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    find_subslice(haystack, needle).is_some()
}

/// Construct the `gpui_renderer_d3d11` empty-shader runtime error sentinel dynamically
/// so the contiguous ASCII literal is never emitted into `dbt.exe`'s own `.rdata`.
fn build_missing_shader_sentinel() -> Vec<u8> {
    let p1 = black_box(b"gpui_renderer_d3d11".as_slice());
    let p2 = black_box(b" was built without ".as_slice());
    let p3 = black_box(b"compiled shaders".as_slice());
    let mut out = Vec::with_capacity(p1.len() + p2.len() + p3.len());
    out.extend_from_slice(p1);
    out.extend_from_slice(p2);
    out.extend_from_slice(p3);
    out
}

/// Returns `true` if `bytes` contains `gpui_renderer_d3d11`'s uncompiled-shader error string,
/// which LLVM only retains when one or more embedded `.cso` blobs were 0 bytes.
pub fn contains_missing_shader_sentinel(bytes: &[u8]) -> bool {
    let sentinel = build_missing_shader_sentinel();
    contains_bytes(bytes, &sentinel)
}

/// Parse a single DXBC container starting at `bytes[0..]` if valid, returning `(total_size, stage)`.
pub fn parse_dxbc_at(slice: &[u8]) -> Option<(usize, DxbcShaderStage)> {
    if slice.len() < MIN_DXBC_BYTES || &slice[0..4] != b"DXBC" {
        return None;
    }
    let version = u32::from_le_bytes([slice[20], slice[21], slice[22], slice[23]]);
    if version != 1 {
        return None;
    }
    let total_size = u32::from_le_bytes([slice[24], slice[25], slice[26], slice[27]]) as usize;
    if !(MIN_DXBC_BYTES..=MAX_DXBC_BYTES).contains(&total_size) || total_size > slice.len() {
        return None;
    }
    let chunk_count = u32::from_le_bytes([slice[28], slice[29], slice[30], slice[31]]) as usize;
    if !(1..=32).contains(&chunk_count) {
        return None;
    }
    let table_end = 32 + 4 * chunk_count;
    if table_end > total_size {
        return None;
    }

    let container = &slice[..total_size];
    let mut stage: Option<DxbcShaderStage> = None;

    for idx in 0..chunk_count {
        let off_pos = 32 + idx * 4;
        let chunk_off = u32::from_le_bytes([
            container[off_pos],
            container[off_pos + 1],
            container[off_pos + 2],
            container[off_pos + 3],
        ]) as usize;
        if chunk_off < table_end || chunk_off + 8 > total_size {
            return None;
        }
        let tag = &container[chunk_off..chunk_off + 4];
        let chunk_size = u32::from_le_bytes([
            container[chunk_off + 4],
            container[chunk_off + 5],
            container[chunk_off + 6],
            container[chunk_off + 7],
        ]) as usize;
        if chunk_off.checked_add(8)?.checked_add(chunk_size)? > total_size {
            return None;
        }
        if (tag == b"SHDR" || tag == b"SHEX") && chunk_size >= 4 {
            let ver_token = u32::from_le_bytes([
                container[chunk_off + 8],
                container[chunk_off + 9],
                container[chunk_off + 10],
                container[chunk_off + 11],
            ]);
            let prog_type = (ver_token >> 16) as u16;
            stage = Some(match prog_type {
                0 => DxbcShaderStage::Pixel,
                1 => DxbcShaderStage::Vertex,
                other => DxbcShaderStage::Other(other),
            });
        }
    }

    stage.map(|s| (total_size, s))
}

/// Scan a PE image and extract all structurally valid embedded DXBC shader containers.
pub fn extract_valid_dxbc_blobs(bytes: &[u8]) -> Vec<DxbcBlob<'_>> {
    let mut blobs = Vec::new();
    let mut pos = 0usize;
    while pos + MIN_DXBC_BYTES <= bytes.len() {
        let Some(rel) = find_subslice(&bytes[pos..], b"DXBC") else {
            break;
        };
        let hit = pos + rel;
        if let Some((total_size, stage)) = parse_dxbc_at(&bytes[hit..]) {
            blobs.push(DxbcBlob {
                offset: hit,
                bytes: &bytes[hit..hit + total_size],
                stage,
            });
            pos = hit + total_size;
        } else {
            pos = hit + 4;
        }
    }
    blobs
}

/// Extract all `https://...latest.json` URLs embedded in raw binary bytes.
/// Walks backward from each `latest.json` occurrence to handle non-null-terminated Rust `.rdata`.
pub fn extract_latest_json_urls(bytes: &[u8]) -> Vec<String> {
    let needle = b"latest.json";
    let mut urls = Vec::new();
    let mut pos = 0usize;
    while pos + needle.len() <= bytes.len() {
        let Some(rel) = find_subslice(&bytes[pos..], needle) else {
            break;
        };
        let end = pos + rel + needle.len();
        let search_start = end.saturating_sub(256);
        let window = &bytes[search_start..end];
        if let Some(scheme_rel) = find_last_subslice(window, b"https://") {
            let candidate = &window[scheme_rel..];
            if candidate
                .iter()
                .all(|&b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\'' | b'<' | b'>' | b'\\'))
            {
                if let Ok(s) = std::str::from_utf8(candidate) {
                    let s = s.to_string();
                    if !urls.contains(&s) {
                        urls.push(s);
                    }
                }
            }
        }
        pos = end;
    }
    urls
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&i| &haystack[i..i + needle.len()] == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_synthetic_pe64(payload: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; 0x100 + payload.len()];
        buf[0] = b'M';
        buf[1] = b'Z';
        let pe_off: u32 = 0x80;
        buf[0x3c..0x40].copy_from_slice(&pe_off.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        buf[0x80 + 24..0x80 + 26].copy_from_slice(&0x020Bu16.to_le_bytes());
        buf[0x100..].copy_from_slice(payload);
        buf
    }

    fn make_synthetic_dxbc(stage: DxbcShaderStage) -> Vec<u8> {
        let prog_type: u32 = match stage {
            DxbcShaderStage::Pixel => 0,
            DxbcShaderStage::Vertex => 1,
            DxbcShaderStage::Other(v) => v as u32,
        };
        let chunk_off: u32 = 36;
        let chunk_payload = [((prog_type << 16) | 0x0041).to_le_bytes(), [0u8; 4]].concat();
        let total_size: u32 = chunk_off + 8 + chunk_payload.len() as u32 + 24;
        let mut out = vec![0u8; total_size as usize];
        out[0..4].copy_from_slice(b"DXBC");
        out[20..24].copy_from_slice(&1u32.to_le_bytes());
        out[24..28].copy_from_slice(&total_size.to_le_bytes());
        out[28..32].copy_from_slice(&1u32.to_le_bytes());
        out[32..36].copy_from_slice(&chunk_off.to_le_bytes());
        out[36..40].copy_from_slice(b"SHEX");
        out[40..44].copy_from_slice(&(chunk_payload.len() as u32).to_le_bytes());
        out[44..44 + chunk_payload.len()].copy_from_slice(&chunk_payload);
        out
    }

    #[test]
    fn pe64_header_validation_accepts_amd64_and_rejects_corrupt() {
        let valid = make_synthetic_pe64(b"hello");
        assert!(validate_pe64_header(&valid).is_ok());

        let mut bad_mz = valid.clone();
        bad_mz[0] = b'X';
        assert!(validate_pe64_header(&bad_mz).is_err());

        let mut bad_machine = valid.clone();
        bad_machine[0x84..0x86].copy_from_slice(&0x014Cu16.to_le_bytes());
        assert!(validate_pe64_header(&bad_machine).is_err());

        let mut bad_opt = valid.clone();
        bad_opt[0x80 + 24..0x80 + 26].copy_from_slice(&0x010Bu16.to_le_bytes());
        assert!(validate_pe64_header(&bad_opt).is_err());
    }

    #[test]
    fn dxbc_extractor_counts_valid_shaders_and_ignores_fake_magic() {
        let mut payload = Vec::new();
        payload.extend_from_slice(b"fakeDXBCnot-a-real-container00000000000000000000000000000000");
        for i in 0..8 {
            payload.extend_from_slice(&make_synthetic_dxbc(DxbcShaderStage::Vertex));
            payload.extend_from_slice(&make_synthetic_dxbc(DxbcShaderStage::Pixel));
            payload.push(i as u8);
        }
        let pe = make_synthetic_pe64(&payload);
        let blobs = extract_valid_dxbc_blobs(&pe);
        assert_eq!(blobs.len(), 16);
        assert_eq!(
            blobs
                .iter()
                .filter(|b| b.stage == DxbcShaderStage::Vertex)
                .count(),
            8
        );
        assert_eq!(
            blobs
                .iter()
                .filter(|b| b.stage == DxbcShaderStage::Pixel)
                .count(),
            8
        );
    }

    #[test]
    fn missing_shader_sentinel_detected_and_not_triggered_on_clean_binary() {
        let clean = make_synthetic_pe64(b"ordinary binary content");
        assert!(!contains_missing_shader_sentinel(&clean));

        let mut poisoned = clean;
        poisoned.extend_from_slice(&build_missing_shader_sentinel());
        assert!(contains_missing_shader_sentinel(&poisoned));
    }

    #[test]
    fn latest_json_url_extractor_handles_adjacent_rdata_literals() {
        let mut data = Vec::new();
        data.extend_from_slice(b"prefix");
        data.extend_from_slice(b"https://example.invalid/dbt/latest.json");
        data.extend_from_slice(b"NEXT_LITERAL_WITHOUT_NULL");
        let urls = extract_latest_json_urls(&data);
        assert_eq!(urls, vec!["https://example.invalid/dbt/latest.json"]);
    }
}
