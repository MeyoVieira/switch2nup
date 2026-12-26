use thiserror::Error;

pub const MAGIC: [u8; 4] = *b"NUP\x01";
pub const TOC_MAGIC: [u8; 4] = *b"TOC\x01";
pub const HEADER_SIZE: usize = 0x80;
pub const TOC_HEADER_SIZE: usize = 0x30;
pub const PKG_SIZE: usize = 0x40;
pub const DIR_SIZE: usize = 0x18;
pub const FILE_SIZE: usize = 0x50;
pub const EXTENT_ALIGN: u64 = 16;
pub const NO_DIR: u32 = 0xFFFF_FFFF;

pub const PKG_FLAG_STANDALONE_UPDATE: u8 = 0x01;

// Meta TLV types (SPEC.md §5)
pub const TLV_NPDM: u16 = 0x0001;
pub const TLV_NACP: u16 = 0x0002;
pub const TLV_ICON: u16 = 0x0003;
pub const TLV_DISPLAY_VERSION: u16 = 0x0004;
pub const TLV_TITLE_NAME: u16 = 0x0005;
pub const TLV_PUBLISHER: u16 = 0x0006;
pub const TLV_BUILD_ID: u16 = 0x0007;
pub const TLV_SOURCE_DUMP: u16 = 0x0008;
pub const TLV_LOCALIZED_TITLES: u16 = 0x0009;
pub const TLV_LOCALIZED_ICONS: u16 = 0x000A;

#[derive(Debug, Error)]
pub enum NupError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid NUP format: {0}")]
    Format(String),
    #[error("Operation cancelled")]
    Cancelled,
}

pub type NupResult<T> = Result<T, NupError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Codec {
    Raw = 0,
    Zstd = 1,
}

impl TryFrom<u8> for Codec {
    type Error = NupError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Codec::Raw),
            1 => Ok(Codec::Zstd),
            other => Err(NupError::Format(format!("Unknown codec id: {other}"))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum PackageKind {
    Base = 0,
    Update = 1,
    Addon = 2,
    AddonUpdate = 3,
    System = 4,
}

impl PackageKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PackageKind::Base => "base",
            PackageKind::Update => "update",
            PackageKind::Addon => "addon",
            PackageKind::AddonUpdate => "addon_update",
            PackageKind::System => "system",
        }
    }
}

impl TryFrom<u8> for PackageKind {
    type Error = NupError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(PackageKind::Base),
            1 => Ok(PackageKind::Update),
            2 => Ok(PackageKind::Addon),
            3 => Ok(PackageKind::AddonUpdate),
            4 => Ok(PackageKind::System),
            other => Err(NupError::Format(format!("Unknown package kind: {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupSuperblock {
    pub header_size: u16,
    pub header_version: u16,
    pub toc_offset: u64,
    pub toc_size: u64,
    pub toc_sha256: [u8; 32],
    pub blob_offset: u64,
    pub file_size: u64,
    pub package_count: u32,
    pub flags: u32,
    pub uuid: [u8; 16],
}

impl NupSuperblock {
    pub fn encode(&self) -> [u8; HEADER_SIZE] {
        let mut buf = [0u8; HEADER_SIZE];
        buf[0x00..0x04].copy_from_slice(&MAGIC);
        buf[0x04..0x06].copy_from_slice(&self.header_size.to_le_bytes());
        buf[0x06..0x08].copy_from_slice(&self.header_version.to_le_bytes());
        buf[0x08..0x10].copy_from_slice(&self.toc_offset.to_le_bytes());
        buf[0x10..0x18].copy_from_slice(&self.toc_size.to_le_bytes());
        buf[0x18..0x38].copy_from_slice(&self.toc_sha256);
        buf[0x38..0x40].copy_from_slice(&self.blob_offset.to_le_bytes());
        buf[0x40..0x48].copy_from_slice(&self.file_size.to_le_bytes());
        buf[0x48..0x4C].copy_from_slice(&self.package_count.to_le_bytes());
        buf[0x4C..0x50].copy_from_slice(&self.flags.to_le_bytes());
        buf[0x50..0x60].copy_from_slice(&self.uuid);
        // 0x60..0x80 reserved zeros
        buf
    }

    pub fn decode(buf: &[u8]) -> NupResult<Self> {
        if buf.len() < HEADER_SIZE {
            return Err(NupError::Format(format!(
                "Superblock truncated: {} < {}",
                buf.len(),
                HEADER_SIZE
            )));
        }
        if &buf[0x00..0x03] != b"NUP" {
            return Err(NupError::Format(format!(
                "Bad magic: {:?}",
                &buf[0x00..0x04]
            )));
        }
        if buf[0x03] != 1 {
            return Err(NupError::Format(format!(
                "Unsupported NUP major version: {}",
                buf[0x03]
            )));
        }
        let header_size = u16::from_le_bytes(buf[0x04..0x06].try_into().unwrap());
        let header_version = u16::from_le_bytes(buf[0x06..0x08].try_into().unwrap());
        let toc_offset = u64::from_le_bytes(buf[0x08..0x10].try_into().unwrap());
        let toc_size = u64::from_le_bytes(buf[0x10..0x18].try_into().unwrap());
        let mut toc_sha256 = [0u8; 32];
        toc_sha256.copy_from_slice(&buf[0x18..0x38]);
        let blob_offset = u64::from_le_bytes(buf[0x38..0x40].try_into().unwrap());
        let file_size = u64::from_le_bytes(buf[0x40..0x48].try_into().unwrap());
        let package_count = u32::from_le_bytes(buf[0x48..0x4C].try_into().unwrap());
        let flags = u32::from_le_bytes(buf[0x4C..0x50].try_into().unwrap());
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&buf[0x50..0x60]);

        if (header_size as usize) < HEADER_SIZE {
            return Err(NupError::Format(format!(
                "header_size {header_size:#x} < {HEADER_SIZE:#x}"
            )));
        }
        if flags != 0 {
            return Err(NupError::Format(format!(
                "Unknown superblock flags: {flags:#x}"
            )));
        }
        if buf[0x60..0x80].iter().any(|&b| b != 0) {
            return Err(NupError::Format(
                "Superblock reserved bytes are non-zero".into(),
            ));
        }

        Ok(Self {
            header_size,
            header_version,
            toc_offset,
            toc_size,
            toc_sha256,
            blob_offset,
            file_size,
            package_count,
            flags,
            uuid,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupTocHeader {
    pub package_count: u32,
    pub dir_count: u64,
    pub file_count: u64,
    pub string_pool_off: u64,
    pub string_pool_size: u64,
}

impl NupTocHeader {
    pub fn encode(&self) -> [u8; TOC_HEADER_SIZE] {
        let mut buf = [0u8; TOC_HEADER_SIZE];
        buf[0x00..0x04].copy_from_slice(&TOC_MAGIC);
        buf[0x04..0x08].copy_from_slice(&self.package_count.to_le_bytes());
        buf[0x08..0x10].copy_from_slice(&self.dir_count.to_le_bytes());
        buf[0x10..0x18].copy_from_slice(&self.file_count.to_le_bytes());
        buf[0x18..0x20].copy_from_slice(&self.string_pool_off.to_le_bytes());
        buf[0x20..0x28].copy_from_slice(&self.string_pool_size.to_le_bytes());
        // 0x28..0x30 reserved zero
        buf
    }

    pub fn decode(buf: &[u8]) -> NupResult<Self> {
        if buf.len() < TOC_HEADER_SIZE {
            return Err(NupError::Format("TOC header truncated".into()));
        }
        if buf[0x00..0x04] != TOC_MAGIC {
            return Err(NupError::Format(format!(
                "Invalid TOC magic: {:?}",
                &buf[0x00..0x04]
            )));
        }
        let package_count = u32::from_le_bytes(buf[0x04..0x08].try_into().unwrap());
        let dir_count = u64::from_le_bytes(buf[0x08..0x10].try_into().unwrap());
        let file_count = u64::from_le_bytes(buf[0x10..0x18].try_into().unwrap());
        let string_pool_off = u64::from_le_bytes(buf[0x18..0x20].try_into().unwrap());
        let string_pool_size = u64::from_le_bytes(buf[0x20..0x28].try_into().unwrap());
        let reserved = u64::from_le_bytes(buf[0x28..0x30].try_into().unwrap());
        if reserved != 0 {
            return Err(NupError::Format("TOC header reserved field non-zero".into()));
        }
        Ok(Self {
            package_count,
            dir_count,
            file_count,
            string_pool_off,
            string_pool_size,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupPackage {
    pub title_id: u64,
    pub root_dir: u32,
    pub exefs_dir: u32,
    pub romfs_dir: u32,
    pub version: u32,
    pub kind: PackageKind,
    pub flags: u8,
    pub meta_offset: u64,
    pub meta_size: u32,
}

impl NupPackage {
    pub fn encode(&self) -> [u8; PKG_SIZE] {
        let mut buf = [0u8; PKG_SIZE];
        buf[0x00..0x08].copy_from_slice(&self.title_id.to_le_bytes());
        buf[0x08..0x0C].copy_from_slice(&self.root_dir.to_le_bytes());
        buf[0x0C..0x10].copy_from_slice(&self.exefs_dir.to_le_bytes());
        buf[0x10..0x14].copy_from_slice(&self.romfs_dir.to_le_bytes());
        buf[0x14..0x18].copy_from_slice(&self.version.to_le_bytes());
        buf[0x18] = self.kind as u8;
        buf[0x19] = self.flags;
        // 0x1A..0x20 reserved zero
        buf[0x20..0x28].copy_from_slice(&self.meta_offset.to_le_bytes());
        buf[0x28..0x2C].copy_from_slice(&self.meta_size.to_le_bytes());
        // 0x2C..0x40 reserved3 zero
        buf
    }

    pub fn decode(buf: &[u8]) -> NupResult<Self> {
        if buf.len() < PKG_SIZE {
            return Err(NupError::Format("NupPackage truncated".into()));
        }
        let title_id = u64::from_le_bytes(buf[0x00..0x08].try_into().unwrap());
        let root_dir = u32::from_le_bytes(buf[0x08..0x0C].try_into().unwrap());
        let exefs_dir = u32::from_le_bytes(buf[0x0C..0x10].try_into().unwrap());
        let romfs_dir = u32::from_le_bytes(buf[0x10..0x14].try_into().unwrap());
        let version = u32::from_le_bytes(buf[0x14..0x18].try_into().unwrap());
        let kind = PackageKind::try_from(buf[0x18])?;
        let flags = buf[0x19];
        if buf[0x1A..0x20].iter().any(|&b| b != 0) || buf[0x2C..0x40].iter().any(|&b| b != 0) {
            return Err(NupError::Format("NupPackage reserved bytes non-zero".into()));
        }
        let meta_offset = u64::from_le_bytes(buf[0x20..0x28].try_into().unwrap());
        let meta_size = u32::from_le_bytes(buf[0x28..0x2C].try_into().unwrap());
        Ok(Self {
            title_id,
            root_dir,
            exefs_dir,
            romfs_dir,
            version,
            kind,
            flags,
            meta_offset,
            meta_size,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupDir {
    pub name_off: u32,
    pub name_len: u32,
    pub first_child: u32,
    pub child_count: u32,
}

impl NupDir {
    pub fn encode(&self) -> [u8; DIR_SIZE] {
        let mut buf = [0u8; DIR_SIZE];
        buf[0x00..0x04].copy_from_slice(&self.name_off.to_le_bytes());
        buf[0x04..0x08].copy_from_slice(&self.name_len.to_le_bytes());
        buf[0x08..0x0C].copy_from_slice(&self.first_child.to_le_bytes());
        buf[0x0C..0x10].copy_from_slice(&self.child_count.to_le_bytes());
        // 0x10..0x18 reserved zero
        buf
    }

    pub fn decode(buf: &[u8]) -> NupResult<Self> {
        if buf.len() < DIR_SIZE {
            return Err(NupError::Format("NupDir truncated".into()));
        }
        let name_off = u32::from_le_bytes(buf[0x00..0x04].try_into().unwrap());
        let name_len = u32::from_le_bytes(buf[0x04..0x08].try_into().unwrap());
        let first_child = u32::from_le_bytes(buf[0x08..0x0C].try_into().unwrap());
        let child_count = u32::from_le_bytes(buf[0x0C..0x10].try_into().unwrap());
        let reserved = u64::from_le_bytes(buf[0x10..0x18].try_into().unwrap());
        if reserved != 0 {
            return Err(NupError::Format("NupDir reserved bytes non-zero".into()));
        }
        Ok(Self {
            name_off,
            name_len,
            first_child,
            child_count,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NupFile {
    pub name_off: u32,
    pub name_len: u32,
    pub size: u64,
    pub extent_offset: u64,
    pub extent_size: u64,
    pub sha256: [u8; 32],
    pub codec: Codec,
    pub codec_flags: u8,
}

impl NupFile {
    pub fn encode(&self) -> [u8; FILE_SIZE] {
        let mut buf = [0u8; FILE_SIZE];
        buf[0x00..0x04].copy_from_slice(&self.name_off.to_le_bytes());
        buf[0x04..0x08].copy_from_slice(&self.name_len.to_le_bytes());
        buf[0x08..0x10].copy_from_slice(&self.size.to_le_bytes());
        buf[0x10..0x18].copy_from_slice(&self.extent_offset.to_le_bytes());
        buf[0x18..0x20].copy_from_slice(&self.extent_size.to_le_bytes());
        buf[0x20..0x40].copy_from_slice(&self.sha256);
        buf[0x40] = self.codec as u8;
        buf[0x41] = self.codec_flags;
        // 0x42..0x50 reserved zero
        buf
    }

    pub fn decode(buf: &[u8]) -> NupResult<Self> {
        if buf.len() < FILE_SIZE {
            return Err(NupError::Format("NupFile truncated".into()));
        }
        let name_off = u32::from_le_bytes(buf[0x00..0x04].try_into().unwrap());
        let name_len = u32::from_le_bytes(buf[0x04..0x08].try_into().unwrap());
        let size = u64::from_le_bytes(buf[0x08..0x10].try_into().unwrap());
        let extent_offset = u64::from_le_bytes(buf[0x10..0x18].try_into().unwrap());
        let extent_size = u64::from_le_bytes(buf[0x18..0x20].try_into().unwrap());
        let mut sha256 = [0u8; 32];
        sha256.copy_from_slice(&buf[0x20..0x40]);
        let codec = Codec::try_from(buf[0x40])?;
        let codec_flags = buf[0x41];
        if codec_flags != 0 {
            return Err(NupError::Format(format!(
                "Unknown codec_flags: {codec_flags:#x}"
            )));
        }
        if buf[0x42..0x50].iter().any(|&b| b != 0) {
            return Err(NupError::Format("NupFile reserved bytes non-zero".into()));
        }
        if size == 0 && (extent_offset != 0 || extent_size != 0 || codec != Codec::Raw) {
            return Err(NupError::Format(
                "Zero-size file has non-empty extent or non-raw codec".into(),
            ));
        }
        if size > 0 && extent_size == 0 {
            return Err(NupError::Format(
                "Non-zero file has empty extent_size".into(),
            ));
        }
        Ok(Self {
            name_off,
            name_len,
            size,
            extent_offset,
            extent_size,
            sha256,
            codec,
            codec_flags,
        })
    }
}

pub fn align_up(value: u64, align: u64) -> u64 {
    debug_assert!(align.is_power_of_two());
    (value + align - 1) & !(align - 1)
}
