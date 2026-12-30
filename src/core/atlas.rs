use std::collections::HashMap;

/// Binary magic for DBT Portrait Atlas v1 (legacy `FPA1` wire magic preserved).
/// Layout:
/// - 4 bytes: b"FPA1"
/// - 2 bytes (LE u16): format version (1)
/// - 2 bytes (LE u16): hero count N
/// - N * 12 bytes index entries: `[hero_id: u16 LE, offset: u32 LE, length: u32 LE, reserved: u16 LE]`
/// - Payload: concatenated encoded JPEG/PNG portrait blobs (16:9).
pub const ATLAS_MAGIC: &[u8; 4] = b"FPA1";
pub const ATLAS_VERSION: u16 = 1;
const HEADER_LEN: usize = 8;
const ENTRY_LEN: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasEntry {
    pub hero_id: u16,
    pub offset: u32,
    pub length: u32,
}

#[derive(Debug, Clone)]
pub struct PortraitAtlas<'a> {
    raw: &'a [u8],
    index: HashMap<u16, (usize, usize)>,
}

impl<'a> PortraitAtlas<'a> {
    pub fn parse(raw: &'a [u8]) -> Result<Self, String> {
        if raw.len() < HEADER_LEN {
            return Err("portrait atlas truncated header".into());
        }
        if &raw[0..4] != ATLAS_MAGIC {
            return Err("portrait atlas invalid magic".into());
        }
        let version = u16::from_le_bytes([raw[4], raw[5]]);
        if version != ATLAS_VERSION {
            return Err(format!("unsupported portrait atlas version {version}"));
        }
        let count = u16::from_le_bytes([raw[6], raw[7]]) as usize;
        let table_end = HEADER_LEN + count * ENTRY_LEN;
        if raw.len() < table_end {
            return Err("portrait atlas truncated index table".into());
        }

        let mut index = HashMap::with_capacity(count);
        for i in 0..count {
            let base = HEADER_LEN + i * ENTRY_LEN;
            let hero_id = u16::from_le_bytes([raw[base], raw[base + 1]]);
            let offset = u32::from_le_bytes([
                raw[base + 2],
                raw[base + 3],
                raw[base + 4],
                raw[base + 5],
            ]) as usize;
            let length = u32::from_le_bytes([
                raw[base + 6],
                raw[base + 7],
                raw[base + 8],
                raw[base + 9],
            ]) as usize;
            let end = offset
                .checked_add(length)
                .ok_or_else(|| format!("portrait atlas overflow for hero {hero_id}"))?;
            if offset < table_end || end > raw.len() {
                return Err(format!(
                    "portrait atlas out-of-bounds slice for hero {hero_id}"
                ));
            }
            index.insert(hero_id, (offset, end));
        }

        Ok(Self { raw, index })
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn get(&self, hero_id: u16) -> Option<&'a [u8]> {
        let &(start, end) = self.index.get(&hero_id)?;
        Some(&self.raw[start..end])
    }

    pub fn entries(&self) -> impl Iterator<Item = (u16, &'a [u8])> + '_ {
        self.index
            .iter()
            .map(|(&id, &(start, end))| (id, &self.raw[start..end]))
    }
}

/// Encode `(hero_id, image_bytes)` pairs into an `FPA1` binary atlas.
pub fn encode_atlas(items: &[(u16, Vec<u8>)]) -> Result<Vec<u8>, String> {
    if items.len() > u16::MAX as usize {
        return Err("too many heroes for atlas".into());
    }
    let count = items.len();
    let table_end = HEADER_LEN + count * ENTRY_LEN;
    let payload_len: usize = items.iter().map(|(_, b)| b.len()).sum();
    let mut out = Vec::with_capacity(table_end + payload_len);

    out.extend_from_slice(ATLAS_MAGIC);
    out.extend_from_slice(&ATLAS_VERSION.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());

    let mut cursor = table_end;
    for (hero_id, bytes) in items {
        let offset = u32::try_from(cursor).map_err(|_| "atlas exceeds 4GB")?;
        let length = u32::try_from(bytes.len()).map_err(|_| "portrait exceeds 4GB")?;
        out.extend_from_slice(&hero_id.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        cursor += bytes.len();
    }

    for (_, bytes) in items {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_portrait_atlas() {
        let items = vec![
            (1u16, vec![0xFF, 0xD8, 0x01, 0x02]),
            (11u16, vec![0xFF, 0xD8, 0xAA, 0xBB, 0xCC]),
            (155u16, vec![0x89, 0x50, 0x4E, 0x47]),
        ];
        let bin = encode_atlas(&items).expect("encode");
        let parsed = PortraitAtlas::parse(&bin).expect("parse");
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed.get(1), Some(&[0xFF, 0xD8, 0x01, 0x02][..]));
        assert_eq!(parsed.get(11), Some(&[0xFF, 0xD8, 0xAA, 0xBB, 0xCC][..]));
        assert_eq!(parsed.get(155), Some(&[0x89, 0x50, 0x4E, 0x47][..]));
        assert_eq!(parsed.get(999), None);
    }
}
