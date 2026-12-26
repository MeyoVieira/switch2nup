use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256};

use super::format::{
    Codec, NupDir, NupError, NupFile, NupPackage, NupResult, NupSuperblock, NupTocHeader,
    PackageKind, DIR_SIZE, EXTENT_ALIGN, FILE_SIZE, HEADER_SIZE, NO_DIR, PKG_SIZE, TOC_HEADER_SIZE,
};
use super::meta::parse_meta_block;

#[derive(Debug, Clone, serde::Serialize)]
pub struct VerifiedPackageInfo {
    pub title_id: String,
    pub version: u32,
    pub kind: PackageKind,
    pub has_exefs: bool,
    pub has_romfs: bool,
    pub standalone_update: bool,
    pub meta_tlv_count: usize,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct NupVerifyReport {
    pub file_size: u64,
    pub uuid_hex: String,
    pub package_count: usize,
    pub dir_count: usize,
    pub file_count: usize,
    pub uncompressed_bytes: u64,
    pub stored_extent_bytes: u64,
    pub zstd_files: usize,
    pub raw_files: usize,
    pub packages: Vec<VerifiedPackageInfo>,
}

/// Strictly verify a `.nup` v1 file against `a55uka/nup` `SPEC.md` §6.1.
/// When `verify_contents` is true, also decompresses and checks every file's SHA-256.
pub fn verify_nup(path: &Path, verify_contents: bool) -> NupResult<NupVerifyReport> {
    let mut file = File::open(path)?;
    let actual_len = file.metadata()?.len();
    if actual_len < HEADER_SIZE as u64 {
        return Err(NupError::Format("File smaller than NUP superblock".into()));
    }

    let mut header_buf = [0u8; HEADER_SIZE];
    file.read_exact(&mut header_buf)?;
    let sb = NupSuperblock::decode(&header_buf)?;

    if sb.file_size != actual_len {
        return Err(NupError::Format(format!(
            "Superblock file_size {} != actual file length {}",
            sb.file_size, actual_len
        )));
    }
    if sb.toc_offset != sb.header_size as u64 {
        return Err(NupError::Format(format!(
            "toc_offset {} != header_size {}",
            sb.toc_offset, sb.header_size
        )));
    }
    if sb.blob_offset % EXTENT_ALIGN != 0 {
        return Err(NupError::Format(format!(
            "blob_offset {} is not 16-byte aligned",
            sb.blob_offset
        )));
    }
    let toc_end = sb
        .toc_offset
        .checked_add(sb.toc_size)
        .ok_or_else(|| NupError::Format("TOC end overflow".into()))?;
    if sb.blob_offset < toc_end || sb.blob_offset > sb.file_size {
        return Err(NupError::Format(
            "blob_offset overlaps TOC or exceeds file_size".into(),
        ));
    }
    if sb.package_count == 0 {
        return Err(NupError::Format("package_count must be >= 1".into()));
    }

    // Read TOC & verify SHA-256
    file.seek(SeekFrom::Start(sb.toc_offset))?;
    let mut toc = vec![0u8; sb.toc_size as usize];
    file.read_exact(&mut toc)?;

    let mut toc_hasher = Sha256::new();
    toc_hasher.update(&toc);
    let actual_toc_sha: [u8; 32] = toc_hasher.finalize().into();
    if actual_toc_sha != sb.toc_sha256 {
        return Err(NupError::Format("TOC SHA-256 mismatch".into()));
    }

    let toc_hdr = NupTocHeader::decode(&toc)?;
    if toc_hdr.package_count != sb.package_count {
        return Err(NupError::Format(
            "TOC package_count does not match superblock".into(),
        ));
    }

    let mut pos = TOC_HEADER_SIZE;
    let mut packages = Vec::with_capacity(toc_hdr.package_count as usize);
    for _ in 0..toc_hdr.package_count {
        if pos + PKG_SIZE > toc.len() {
            return Err(NupError::Format("TOC truncated inside packages".into()));
        }
        packages.push(NupPackage::decode(&toc[pos..pos + PKG_SIZE])?);
        pos += PKG_SIZE;
    }

    let mut dirs = Vec::with_capacity(toc_hdr.dir_count as usize);
    for _ in 0..toc_hdr.dir_count {
        if pos + DIR_SIZE > toc.len() {
            return Err(NupError::Format("TOC truncated inside dirs".into()));
        }
        dirs.push(NupDir::decode(&toc[pos..pos + DIR_SIZE])?);
        pos += DIR_SIZE;
    }

    let mut files = Vec::with_capacity(toc_hdr.file_count as usize);
    for _ in 0..toc_hdr.file_count {
        if pos + FILE_SIZE > toc.len() {
            return Err(NupError::Format("TOC truncated inside files".into()));
        }
        files.push(NupFile::decode(&toc[pos..pos + FILE_SIZE])?);
        pos += FILE_SIZE;
    }

    let pool_start = toc_hdr.string_pool_off as usize;
    let pool_end = pool_start
        .checked_add(toc_hdr.string_pool_size as usize)
        .ok_or_else(|| NupError::Format("string_pool overflow".into()))?;
    if pool_start < pos || pool_end > toc.len() {
        return Err(NupError::Format("string_pool out of TOC bounds".into()));
    }
    let children_bytes = pool_start - pos;
    if children_bytes % 4 != 0 {
        return Err(NupError::Format("children array not u32-aligned".into()));
    }
    let child_count_total = children_bytes / 4;
    let mut children = Vec::with_capacity(child_count_total);
    for i in 0..child_count_total {
        let off = pos + i * 4;
        children.push(u32::from_le_bytes(toc[off..off + 4].try_into().unwrap()));
    }
    let string_pool = &toc[pool_start..pool_end];

    let read_name = |off: u32, len: u32| -> NupResult<&str> {
        let start = off as usize;
        let end = start
            .checked_add(len as usize)
            .ok_or_else(|| NupError::Format("String offset overflow".into()))?;
        if end > string_pool.len() {
            return Err(NupError::Format("String exceeds string_pool".into()));
        }
        std::str::from_utf8(&string_pool[start..end])
            .map_err(|_| NupError::Format("Invalid UTF-8 in string_pool".into()))
    };

    // Validate directory children sorting and uniqueness
    let dir_count_u32 = toc_hdr.dir_count as u32;
    let total_nodes = toc_hdr.dir_count + toc_hdr.file_count;
    for d in &dirs {
        let _ = read_name(d.name_off, d.name_len)?;
        let start = d.first_child as usize;
        let end = start + d.child_count as usize;
        if end > children.len() {
            return Err(NupError::Format("Dir child range exceeds children[]".into()));
        }
        let mut prev_name: Option<&str> = None;
        for &cid in &children[start..end] {
            if (cid as u64) >= total_nodes {
                return Err(NupError::Format("Child node id out of bounds".into()));
            }
            let name = if cid < dir_count_u32 {
                let sub = &dirs[cid as usize];
                read_name(sub.name_off, sub.name_len)?
            } else {
                let f = &files[(cid - dir_count_u32) as usize];
                read_name(f.name_off, f.name_len)?
            };
            if let Some(prev) = prev_name {
                if name.as_bytes() <= prev.as_bytes() {
                    return Err(NupError::Format(format!(
                        "Directory children not strictly sorted: '{prev}' before '{name}'"
                    )));
                }
            }
            prev_name = Some(name);
        }
    }

    // Validate packages & meta blocks
    let mut pkg_infos = Vec::with_capacity(packages.len());
    for pkg in &packages {
        if (pkg.root_dir as u64) >= toc_hdr.dir_count {
            return Err(NupError::Format("Package root_dir out of bounds".into()));
        }
        if pkg.exefs_dir != NO_DIR && (pkg.exefs_dir as u64) >= toc_hdr.dir_count {
            return Err(NupError::Format("Package exefs_dir out of bounds".into()));
        }
        if pkg.romfs_dir != NO_DIR && (pkg.romfs_dir as u64) >= toc_hdr.dir_count {
            return Err(NupError::Format("Package romfs_dir out of bounds".into()));
        }
        let mut meta_tlv_count = 0usize;
        if pkg.meta_size > 0 {
            let meta_end = pkg
                .meta_offset
                .checked_add(pkg.meta_size as u64)
                .ok_or_else(|| NupError::Format("Meta block overflow".into()))?;
            if pkg.meta_offset < sb.blob_offset || meta_end > sb.file_size {
                return Err(NupError::Format("Meta block out of file bounds".into()));
            }
            file.seek(SeekFrom::Start(pkg.meta_offset))?;
            let mut meta_buf = vec![0u8; pkg.meta_size as usize];
            file.read_exact(&mut meta_buf)?;
            let tlvs = parse_meta_block(&meta_buf)?;
            meta_tlv_count = tlvs.len();
        }
        pkg_infos.push(VerifiedPackageInfo {
            title_id: format!("{:016x}", pkg.title_id),
            version: pkg.version,
            kind: pkg.kind,
            has_exefs: pkg.exefs_dir != NO_DIR,
            has_romfs: pkg.romfs_dir != NO_DIR,
            standalone_update: (pkg.flags & 0x01) != 0,
            meta_tlv_count,
        });
    }

    // Validate files & extents (and optionally decompress + verify SHA-256)
    let mut uncompressed_bytes = 0u64;
    let mut stored_extent_bytes = 0u64;
    let mut unique_offsets: HashSet<u64> = HashSet::new();
    let mut zstd_files = 0usize;
    let mut raw_files = 0usize;

    for f in &files {
        let _ = read_name(f.name_off, f.name_len)?;
        uncompressed_bytes += f.size;
        match f.codec {
            Codec::Raw => raw_files += 1,
            Codec::Zstd => zstd_files += 1,
        }

        if f.size > 0 {
            if f.extent_offset % EXTENT_ALIGN != 0 {
                return Err(NupError::Format(format!(
                    "File extent_offset {} is not 16-byte aligned",
                    f.extent_offset
                )));
            }
            let extent_end = f
                .extent_offset
                .checked_add(f.extent_size)
                .ok_or_else(|| NupError::Format("File extent end overflow".into()))?;
            if f.extent_offset < sb.blob_offset || extent_end > sb.file_size {
                return Err(NupError::Format("File extent out of blob bounds".into()));
            }
            if unique_offsets.insert(f.extent_offset) {
                stored_extent_bytes += f.extent_size;
            }

            if verify_contents {
                file.seek(SeekFrom::Start(f.extent_offset))?;
                let mut reader = (&mut file).take(f.extent_size);
                let mut hasher = Sha256::new();
                let mut decoded_len = 0u64;
                let mut buf = [0u8; 65536];

                match f.codec {
                    Codec::Raw => loop {
                        let n = reader.read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        hasher.update(&buf[..n]);
                        decoded_len += n as u64;
                    },
                    Codec::Zstd => {
                        let mut dec = zstd::stream::read::Decoder::new(reader)
                            .map_err(|e| NupError::Format(format!("zstd decode error: {e}")))?;
                        loop {
                            let n = dec.read(&mut buf)?;
                            if n == 0 {
                                break;
                            }
                            hasher.update(&buf[..n]);
                            decoded_len += n as u64;
                        }
                    }
                }

                if decoded_len != f.size {
                    return Err(NupError::Format(format!(
                        "Decoded length {} != declared size {}",
                        decoded_len, f.size
                    )));
                }
                let actual_sha: [u8; 32] = hasher.finalize().into();
                if actual_sha != f.sha256 {
                    return Err(NupError::Format("File content SHA-256 mismatch".into()));
                }
            }
        }
    }

    Ok(NupVerifyReport {
        file_size: sb.file_size,
        uuid_hex: hex::encode(sb.uuid),
        package_count: packages.len(),
        dir_count: dirs.len(),
        file_count: files.len(),
        uncompressed_bytes,
        stored_extent_bytes,
        zstd_files,
        raw_files,
        packages: pkg_infos,
    })
}
