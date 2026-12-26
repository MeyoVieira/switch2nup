use std::collections::BTreeMap;

use crate::nup::format::PackageKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CnmtContentType {
    Meta = 0,
    Program = 1,
    Data = 2,
    Control = 3,
    HtmlDocument = 4,
    LegalInformation = 5,
    DeltaFragment = 6,
    Unknown = 255,
}

impl From<u8> for CnmtContentType {
    fn from(v: u8) -> Self {
        match v {
            0 => Self::Meta,
            1 => Self::Program,
            2 => Self::Data,
            3 => Self::Control,
            4 => Self::HtmlDocument,
            5 => Self::LegalInformation,
            6 => Self::DeltaFragment,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CnmtContentEntry {
    pub content_id_hex: String,
    pub size: u64,
    pub content_type: CnmtContentType,
}

#[derive(Debug, Clone)]
pub struct ParsedCnmt {
    pub title_id: u64,
    pub application_id: u64,
    pub version: u32,
    pub kind: PackageKind,
    pub contents: Vec<CnmtContentEntry>,
}

/// Parse a decrypted Nintendo Switch `.cnmt` binary file.
pub fn parse_cnmt(data: &[u8]) -> Result<ParsedCnmt, String> {
    if data.len() < 0x20 {
        return Err(format!("CNMT too small: {} bytes", data.len()));
    }

    let title_id = u64::from_le_bytes(data[0x00..0x08].try_into().unwrap());
    let version = u32::from_le_bytes(data[0x08..0x0C].try_into().unwrap());
    let title_type = data[0x0C];
    let table_offset = u16::from_le_bytes(data[0x0E..0x10].try_into().unwrap()) as usize;
    let content_count = u16::from_le_bytes(data[0x10..0x12].try_into().unwrap()) as usize;

    let kind = match title_type {
        0x80 => PackageKind::Base,
        0x81 => PackageKind::Update,
        0x82 => PackageKind::Addon,
        0x83 => PackageKind::AddonUpdate,
        _ => PackageKind::System,
    };

    // Extended header sits at 0x20..0x20+table_offset
    let application_id = match title_type {
        0x80 => title_id,
        0x81..=0x83 if table_offset >= 8 && data.len() >= 0x28 => {
            let ext_id = u64::from_le_bytes(data[0x20..0x28].try_into().unwrap());
            if ext_id != 0 {
                ext_id
            } else {
                title_id & !0xFFF
            }
        }
        _ => title_id & !0xFFF,
    };

    let entries_start = 0x20 + table_offset;
    let mut contents = Vec::with_capacity(content_count);
    for i in 0..content_count {
        let off = entries_start + i * 0x38;
        if off + 0x38 > data.len() {
            break;
        }
        let cid_hex = hex::encode(&data[off + 0x20..off + 0x30]);
        let mut size_bytes = [0u8; 8];
        size_bytes[0..6].copy_from_slice(&data[off + 0x30..off + 0x36]);
        let size = u64::from_le_bytes(size_bytes);
        let content_type = CnmtContentType::from(data[off + 0x36]);
        contents.push(CnmtContentEntry {
            content_id_hex: cid_hex,
            size,
            content_type,
        });
    }

    Ok(ParsedCnmt {
        title_id,
        application_id,
        version,
        kind,
        contents,
    })
}

/// BCP-47 tags corresponding to the 16 NACP title entries (SPEC.md Appendix B).
pub const NACP_LANGUAGES: [&str; 16] = [
    "en-us", "en-gb", "ja", "fr", "de", "es-419", "es", "it", "nl", "fr-ca", "pt", "ru", "ko",
    "zh-hant", "zh-hans", "pt-br",
];

#[derive(Debug, Clone, Default)]
pub struct ParsedNacp {
    pub default_title: Option<String>,
    pub default_publisher: Option<String>,
    pub display_version: Option<String>,
    pub localized_titles: BTreeMap<String, String>,
}

fn read_cstr(slice: &[u8]) -> Option<String> {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    if end == 0 {
        return None;
    }
    let s = String::from_utf8_lossy(&slice[..end]).trim().to_owned();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Parse a `control.nacp` (`0x4000` bytes) for title names, publisher, and display version.
pub fn parse_nacp(data: &[u8]) -> Result<ParsedNacp, String> {
    if data.len() < 0x3070 {
        return Err(format!("NACP too small: {} bytes", data.len()));
    }

    let mut out = ParsedNacp::default();
    for (idx, &lang) in NACP_LANGUAGES.iter().enumerate() {
        let base = idx * 0x300;
        let title = read_cstr(&data[base..base + 0x200]);
        let publisher = read_cstr(&data[base + 0x200..base + 0x300]);

        if let Some(t) = title {
            if out.default_title.is_none() {
                out.default_title = Some(t.clone());
            }
            out.localized_titles.insert(lang.to_owned(), t);
        }
        if let Some(p) = publisher {
            if out.default_publisher.is_none() {
                out.default_publisher = Some(p);
            }
        }
    }

    out.display_version = read_cstr(&data[0x3060..0x3070]);
    Ok(out)
}

#[derive(Debug, Clone)]
pub struct ParsedTicket {
    pub rights_id_hex: String,
    pub titlekey_hex: Option<String>,
}

/// Parse a Nintendo Switch ES Ticket (`.tik`) to extract `rights_id` and raw common `titlekey`.
pub fn parse_ticket(data: &[u8]) -> Result<ParsedTicket, String> {
    if data.len() < 0x2C0 {
        return Err("Ticket file too small".into());
    }
    let sig_type = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let body_offset = match sig_type {
        0x010000 | 0x010003 => 0x240,
        0x010001 | 0x010004 => 0x140,
        0x010002 | 0x010005 => 0x080,
        other => return Err(format!("Unsupported ticket signature type: {other:#x}")),
    };

    if body_offset + 0x170 > data.len() {
        return Err("Ticket body truncated".into());
    }

    let body = &data[body_offset..];
    let titlekey_type = body[0x141];
    let rights_id_hex = hex::encode(&body[0x160..0x170]);
    let titlekey_hex = if titlekey_type == 0 {
        Some(hex::encode(&body[0x40..0x50]))
    } else {
        None
    };

    Ok(ParsedTicket {
        rights_id_hex,
        titlekey_hex,
    })
}

/// Format an NCM u32 version into a readable string (e.g., 65536 -> "v65536 (1.0.0)").
pub fn format_ncm_version(version: u32) -> String {
    if version == 0 {
        return "v0 (Base)".into();
    }
    let major = (version >> 16) & 0xFFFF;
    let minor = (version >> 8) & 0xFF;
    let micro = version & 0xFF;
    format!("v{version} ({major}.{minor}.{micro})")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cnmt_base_and_entries() {
        let mut buf = vec![0u8; 0x20 + 0x10 + 2 * 0x38];
        buf[0x00..0x08].copy_from_slice(&0x0100_ABCD_0000_0000u64.to_le_bytes());
        buf[0x08..0x0C].copy_from_slice(&0u32.to_le_bytes());
        buf[0x0C] = 0x80; // Application (Base)
        buf[0x0E..0x10].copy_from_slice(&0x10u16.to_le_bytes()); // table_offset
        buf[0x10..0x12].copy_from_slice(&2u16.to_le_bytes()); // 2 entries

        // Entry 0: Program NCA
        let e0 = 0x30;
        buf[e0 + 0x20..e0 + 0x30].copy_from_slice(&[0x11; 16]);
        buf[e0 + 0x36] = 1; // Program

        // Entry 1: Control NCA
        let e1 = 0x30 + 0x38;
        buf[e1 + 0x20..e1 + 0x30].copy_from_slice(&[0x22; 16]);
        buf[e1 + 0x36] = 3; // Control

        let parsed = parse_cnmt(&buf).unwrap();
        assert_eq!(parsed.title_id, 0x0100_ABCD_0000_0000);
        assert_eq!(parsed.application_id, 0x0100_ABCD_0000_0000);
        assert_eq!(parsed.kind, PackageKind::Base);
        assert_eq!(parsed.contents.len(), 2);
        assert_eq!(parsed.contents[0].content_type, CnmtContentType::Program);
        assert_eq!(parsed.contents[0].content_id_hex, "11".repeat(16));
        assert_eq!(parsed.contents[1].content_type, CnmtContentType::Control);
    }

    #[test]
    fn parse_nacp_titles_and_version() {
        let mut buf = vec![0u8; 0x4000];
        buf[0..11].copy_from_slice(b"Super Game\0");
        buf[0x200..0x20A].copy_from_slice(b"Acme Corp\0");
        // Spanish (index 6)
        let es_off = 6 * 0x300;
        buf[es_off..es_off + 12].copy_from_slice(b"Super Juego\0");
        buf[0x3060..0x3066].copy_from_slice(b"1.4.2\0");

        let parsed = parse_nacp(&buf).unwrap();
        assert_eq!(parsed.default_title.as_deref(), Some("Super Game"));
        assert_eq!(parsed.default_publisher.as_deref(), Some("Acme Corp"));
        assert_eq!(parsed.display_version.as_deref(), Some("1.4.2"));
        assert_eq!(
            parsed.localized_titles.get("es").map(String::as_str),
            Some("Super Juego")
        );
    }

    #[test]
    fn parse_common_ticket() {
        let mut buf = vec![0u8; 0x2C0];
        buf[0..4].copy_from_slice(&0x010004u32.to_le_bytes()); // RSA-2048 SHA256 -> body at 0x140
        buf[0x140 + 0x40..0x140 + 0x50].copy_from_slice(&[0xAA; 16]);
        buf[0x140 + 0x141] = 0; // common
        buf[0x140 + 0x160..0x140 + 0x170].copy_from_slice(&[0xBB; 16]);

        let tik = parse_ticket(&buf).unwrap();
        assert_eq!(tik.rights_id_hex, "bb".repeat(16));
        assert_eq!(tik.titlekey_hex.as_deref(), Some("aa".repeat(16).as_str()));
    }
}
