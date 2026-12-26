use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::format::{
    NupError, NupResult, TLV_BUILD_ID, TLV_DISPLAY_VERSION, TLV_ICON, TLV_LOCALIZED_ICONS,
    TLV_LOCALIZED_TITLES, TLV_NACP, TLV_NPDM, TLV_PUBLISHER, TLV_SOURCE_DUMP, TLV_TITLE_NAME,
};

#[derive(Debug, Clone, Default)]
pub struct PackageMetadata {
    pub npdm: Option<Vec<u8>>,
    pub nacp: Option<Vec<u8>>,
    pub icon: Option<Vec<u8>>,
    pub display_version: Option<String>,
    pub title_name: Option<String>,
    pub publisher: Option<String>,
    pub build_id: Option<[u8; 32]>,
    pub source_dump: Option<String>,
    pub localized_titles: BTreeMap<String, String>,
    pub localized_icons: BTreeMap<String, Vec<u8>>,
}

impl PackageMetadata {
    /// Populate `npdm` and `build_id` automatically from an extracted `exefs/` directory.
    pub fn populate_from_exefs(&mut self, exefs_dir: &Path) {
        let npdm_path = exefs_dir.join("main.npdm");
        if self.npdm.is_none() && npdm_path.is_file() {
            if let Ok(bytes) = std::fs::read(&npdm_path) {
                self.npdm = Some(bytes);
            }
        }
        let main_path = exefs_dir.join("main");
        if self.build_id.is_none() && main_path.is_file() {
            self.build_id = extract_nso_build_id(&main_path);
        }
    }

    pub fn serialize(&self) -> Vec<u8> {
        let mut records: BTreeMap<u16, Vec<u8>> = BTreeMap::new();

        if let Some(ref npdm) = self.npdm {
            records.insert(TLV_NPDM, npdm.clone());
        }
        if let Some(ref nacp) = self.nacp {
            records.insert(TLV_NACP, nacp.clone());
        }
        if let Some(ref icon) = self.icon {
            records.insert(TLV_ICON, icon.clone());
        }
        if let Some(ref dv) = self.display_version {
            if !dv.is_empty() {
                records.insert(TLV_DISPLAY_VERSION, dv.as_bytes().to_vec());
            }
        }
        if let Some(ref name) = self.title_name {
            if !name.is_empty() {
                records.insert(TLV_TITLE_NAME, name.as_bytes().to_vec());
            }
        }
        if let Some(ref pub_name) = self.publisher {
            if !pub_name.is_empty() {
                records.insert(TLV_PUBLISHER, pub_name.as_bytes().to_vec());
            }
        }
        if let Some(build_id) = self.build_id {
            records.insert(TLV_BUILD_ID, build_id.to_vec());
        }
        if let Some(ref src) = self.source_dump {
            if !src.is_empty() {
                records.insert(TLV_SOURCE_DUMP, src.as_bytes().to_vec());
            }
        }
        if !self.localized_titles.is_empty() {
            let map: BTreeMap<String, Vec<u8>> = self
                .localized_titles
                .iter()
                .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                .map(|(k, v)| (k.to_ascii_lowercase(), v.as_bytes().to_vec()))
                .collect();
            if !map.is_empty() {
                records.insert(TLV_LOCALIZED_TITLES, encode_localized(&map));
            }
        }
        if !self.localized_icons.is_empty() {
            let map: BTreeMap<String, Vec<u8>> = self
                .localized_icons
                .iter()
                .filter(|(k, v)| !k.is_empty() && !v.is_empty())
                .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                .collect();
            if !map.is_empty() {
                records.insert(TLV_LOCALIZED_ICONS, encode_localized(&map));
            }
        }

        let mut out = Vec::new();
        for (tlv_type, payload) in records {
            out.extend_from_slice(&tlv_type.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            out.extend_from_slice(&payload);
        }
        out
    }
}

pub fn encode_localized(entries: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    for (lang, data) in entries {
        let tag = lang.as_bytes();
        if tag.is_empty() || tag.len() > 255 {
            continue;
        }
        out.push(tag.len() as u8);
        out.extend_from_slice(tag);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

pub fn parse_meta_block(block: &[u8]) -> NupResult<BTreeMap<u16, Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut pos = 0usize;
    while pos + 8 <= block.len() {
        let tlv_type = u16::from_le_bytes(block[pos..pos + 2].try_into().unwrap());
        let _reserved = u16::from_le_bytes(block[pos + 2..pos + 4].try_into().unwrap());
        let size = u32::from_le_bytes(block[pos + 4..pos + 8].try_into().unwrap()) as usize;
        pos += 8;
        if pos + size > block.len() {
            return Err(NupError::Format("Meta TLV record overruns meta block".into()));
        }
        out.entry(tlv_type)
            .or_insert_with(|| block[pos..pos + size].to_vec());
        pos += size;
    }
    Ok(out)
}

/// Read the 64-bit Program/Title ID from a Nintendo Switch `main.npdm` (`META` + `ACI0`).
pub fn extract_npdm_title_id(npdm: &[u8]) -> Option<u64> {
    if npdm.len() < 0x80 || &npdm[0..4] != b"META" {
        return None;
    }
    let aci0_offset = u32::from_le_bytes(npdm[0x70..0x74].try_into().ok()?) as usize;
    let aci0_size = u32::from_le_bytes(npdm[0x74..0x78].try_into().ok()?) as usize;
    if aci0_size < 0x18 || aci0_offset.checked_add(0x18)? > npdm.len() {
        return None;
    }
    if &npdm[aci0_offset..aci0_offset + 4] != b"ACI0" {
        return None;
    }
    let tid = u64::from_le_bytes(npdm[aci0_offset + 0x10..aci0_offset + 0x18].try_into().ok()?);
    if tid == 0 {
        None
    } else {
        Some(tid)
    }
}

/// Extract the 32-byte ModuleId (Build ID) from bytes 0x40..0x60 of an NSO0 or NRO0 `main` binary.
pub fn extract_nso_build_id(path: &Path) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut header = [0u8; 0x60];
    file.read_exact(&mut header).ok()?;
    if &header[0..4] != b"NSO0" && &header[0..4] != b"NRO0" {
        return None;
    }
    let mut build_id = [0u8; 32];
    build_id.copy_from_slice(&header[0x40..0x60]);
    Some(build_id)
}
