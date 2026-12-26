use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use sha2::{Digest, Sha256};

use super::format::{
    align_up, Codec, NupDir, NupError, NupFile, NupPackage, NupResult, NupSuperblock, NupTocHeader,
    PackageKind, DIR_SIZE, EXTENT_ALIGN, FILE_SIZE, HEADER_SIZE, NO_DIR,
    PKG_FLAG_STANDALONE_UPDATE, PKG_SIZE, TOC_HEADER_SIZE,
};
use super::meta::PackageMetadata;

const STREAM_CHUNK_SIZE: usize = 4 * 1024 * 1024; // 4 MiB
const ONE_SHOT_THRESHOLD: u64 = 64 * 1024 * 1024; // 64 MiB

const DEFAULT_EXCLUDED_ARTIFACTS: &[&str] = &[".listing", ".DS_Store", "Thumbs.db"];

#[derive(Debug, Clone)]
pub struct PackageInput {
    pub kind: PackageKind,
    pub title_id: u64,
    pub version: u32,
    pub flags: u8,
    pub root_dir: PathBuf,
    pub metadata: PackageMetadata,
}

#[derive(Debug, Clone)]
pub struct PackOptions {
    pub use_zstd: bool,
    pub zstd_level: i32,
    pub keep_listings: bool,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            use_zstd: true,
            zstd_level: 3,
            keep_listings: false,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PackProgress {
    pub processed_files: usize,
    pub total_files: usize,
    pub processed_bytes: u64,
    pub total_bytes: u64,
    pub current_file: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct PackStats {
    pub output_path: String,
    pub package_count: usize,
    pub total_files: usize,
    pub unique_extents: usize,
    pub deduplicated_files: usize,
    pub uncompressed_bytes: u64,
    pub final_file_size: u64,
}

#[derive(Debug)]
enum TreeEntry {
    Dir(DirBuilder),
    File(FileBuilder),
}

#[derive(Debug)]
struct DirBuilder {
    name: String,
    children: BTreeMap<String, TreeEntry>,
    assigned_id: u32,
}

#[derive(Debug)]
struct FileBuilder {
    name: String,
    src_path: PathBuf,
    size: u64,
    assigned_file_idx: u32,
}

struct FlatDir {
    name: String,
    first_child: u32,
    child_count: u32,
    has_files_recursive: bool,
}

struct FlatFile {
    name: String,
    src_path: PathBuf,
    size: u64,
    extent_offset: u64,
    extent_size: u64,
    sha256: [u8; 32],
    codec: Codec,
}

struct StringPool {
    data: Vec<u8>,
    offsets: HashMap<String, u32>,
}

impl StringPool {
    fn new() -> Self {
        Self {
            data: Vec::new(),
            offsets: HashMap::new(),
        }
    }

    fn intern(&mut self, s: &str) -> (u32, u32) {
        if let Some(&off) = self.offsets.get(s) {
            return (off, s.len() as u32);
        }
        let off = self.data.len() as u32;
        self.data.extend_from_slice(s.as_bytes());
        self.offsets.insert(s.to_owned(), off);
        (off, s.len() as u32)
    }
}

fn scan_dir(path: &Path, name: String, keep_listings: bool) -> NupResult<DirBuilder> {
    let mut children = BTreeMap::new();
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let fname = entry.file_name().to_string_lossy().into_owned();
            if !keep_listings && DEFAULT_EXCLUDED_ARTIFACTS.contains(&fname.as_str()) {
                continue;
            }
            let fpath = entry.path();
            let meta = fs::metadata(&fpath)?;
            if meta.is_dir() {
                let sub = scan_dir(&fpath, fname.clone(), keep_listings)?;
                children.insert(fname, TreeEntry::Dir(sub));
            } else if meta.is_file() {
                children.insert(
                    fname.clone(),
                    TreeEntry::File(FileBuilder {
                        name: fname,
                        src_path: fpath,
                        size: meta.len(),
                        assigned_file_idx: 0,
                    }),
                );
            }
        }
    }
    Ok(DirBuilder {
        name,
        children,
        assigned_id: 0,
    })
}

fn assign_ids(
    dir: &mut DirBuilder,
    dirs: &mut Vec<FlatDir>,
    files: &mut Vec<FlatFile>,
) -> bool {
    let my_id = dirs.len() as u32;
    dir.assigned_id = my_id;
    dirs.push(FlatDir {
        name: dir.name.clone(),
        first_child: 0,
        child_count: dir.children.len() as u32,
        has_files_recursive: false,
    });

    let mut has_files = false;
    for entry in dir.children.values_mut() {
        match entry {
            TreeEntry::Dir(sub) => {
                if assign_ids(sub, dirs, files) {
                    has_files = true;
                }
            }
            TreeEntry::File(f) => {
                let idx = files.len() as u32;
                f.assigned_file_idx = idx;
                files.push(FlatFile {
                    name: f.name.clone(),
                    src_path: f.src_path.clone(),
                    size: f.size,
                    extent_offset: 0,
                    extent_size: 0,
                    sha256: [0u8; 32],
                    codec: Codec::Raw,
                });
                has_files = true;
            }
        }
    }
    dirs[my_id as usize].has_files_recursive = has_files;
    has_files
}

fn populate_children(
    dir: &DirBuilder,
    dir_count: u32,
    dirs: &mut [FlatDir],
    children_slots: &mut Vec<u32>,
) {
    let first_child = children_slots.len() as u32;
    dirs[dir.assigned_id as usize].first_child = first_child;

    // BTreeMap iterates keys in bytewise UTF-8 lexicographic order (SPEC §3.3).
    for entry in dir.children.values() {
        match entry {
            TreeEntry::Dir(sub) => children_slots.push(sub.assigned_id),
            TreeEntry::File(f) => children_slots.push(dir_count + f.assigned_file_idx),
        }
    }

    for entry in dir.children.values() {
        if let TreeEntry::Dir(sub) = entry {
            populate_children(sub, dir_count, dirs, children_slots);
        }
    }
}

fn derive_uuid(packages: &[NupPackage]) -> [u8; 16] {
    let mut hasher = Sha256::new();
    for pkg in packages {
        hasher.update(pkg.title_id.to_le_bytes());
        hasher.update(pkg.version.to_le_bytes());
        hasher.update([pkg.kind as u8]);
    }
    let digest = hasher.finalize();
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(&digest[0..16]);
    uuid
}

fn hash_file(path: &Path, expected_size: u64, cancel: &AtomicBool) -> NupResult<[u8; 32]> {
    let mut reader = BufReader::with_capacity(STREAM_CHUNK_SIZE, File::open(path)?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
    let mut total = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(NupError::Cancelled);
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }

    if total != expected_size {
        return Err(NupError::Format(format!(
            "File size changed while packing: {}",
            path.display()
        )));
    }

    let mut out = [0u8; 32];
    out.copy_from_slice(&hasher.finalize());
    Ok(out)
}

fn zstd_worker_threads() -> u32 {
    std::thread::available_parallelism()
        .map(|n| (n.get() as u32).clamp(1, 16))
        .unwrap_or(4)
}

fn write_zstd_streaming(
    src_path: &Path,
    src_size: u64,
    out: &mut File,
    aligned_offset: u64,
    level: i32,
    cancel: &AtomicBool,
) -> NupResult<Option<u64>> {
    out.seek(SeekFrom::Start(aligned_offset))?;

    struct CountingWriter<'a> {
        file: &'a mut File,
        written: u64,
    }
    impl<'a> Write for CountingWriter<'a> {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let n = self.file.write(buf)?;
            self.written += n as u64;
            Ok(n)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.file.flush()
        }
    }

    let mut cw = CountingWriter {
        file: out,
        written: 0,
    };
    let mut encoder = zstd::stream::write::Encoder::new(&mut cw, level)
        .map_err(|e| NupError::Format(format!("zstd encoder init failed: {e}")))?;
    let _ = encoder.multithread(zstd_worker_threads());
    encoder
        .set_pledged_src_size(Some(src_size))
        .map_err(|e| NupError::Format(format!("zstd set_pledged_src_size failed: {e}")))?;

    let mut reader = BufReader::with_capacity(STREAM_CHUNK_SIZE, File::open(src_path)?);
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
    let mut consumed = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(NupError::Cancelled);
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        encoder.write_all(&buf[..n])?;
        consumed += n as u64;
        // Bail early if compressed output already caught up with consumed input
        if encoder.get_ref().written >= consumed && consumed >= (STREAM_CHUNK_SIZE as u64) {
            drop(encoder);
            return Ok(None);
        }
    }

    let cw_done = encoder.finish()?;
    if cw_done.written < src_size {
        Ok(Some(cw_done.written))
    } else {
        Ok(None)
    }
}

fn write_raw_streaming(
    src_path: &Path,
    out: &mut File,
    aligned_offset: u64,
    cancel: &AtomicBool,
) -> NupResult<u64> {
    out.seek(SeekFrom::Start(aligned_offset))?;
    let mut reader = BufReader::with_capacity(STREAM_CHUNK_SIZE, File::open(src_path)?);
    let mut buf = vec![0u8; STREAM_CHUNK_SIZE];
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(NupError::Cancelled);
        }
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n])?;
        total += n as u64;
    }
    Ok(total)
}

/// Pack one or more packages (Base, Updates, DLCs) into a single NUP v1 container.
pub fn pack_nup<F>(
    output_path: &Path,
    mut packages: Vec<PackageInput>,
    options: &PackOptions,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> NupResult<PackStats>
where
    F: FnMut(PackProgress),
{
    if packages.is_empty() {
        return Err(NupError::Format(
            "Cannot pack NUP with zero packages".into(),
        ));
    }

    let base_count = packages
        .iter()
        .filter(|p| p.kind == PackageKind::Base)
        .count();
    if base_count > 1 {
        return Err(NupError::Format(
            "NUP v1 container supports at most one base package".into(),
        ));
    }

    // SPEC §3.1.2: mark standalone_update if container has no base package
    if base_count == 0 {
        for pkg in &mut packages {
            if pkg.kind == PackageKind::Update {
                pkg.flags |= PKG_FLAG_STANDALONE_UPDATE;
            }
        }
    }

    // Populate NPDM & Build ID automatically if exefs/ is present
    for pkg in &mut packages {
        let exefs = pkg.root_dir.join("exefs");
        if exefs.is_dir() {
            pkg.metadata.populate_from_exefs(&exefs);
        }
    }

    // Scan directory trees
    let mut roots: Vec<DirBuilder> = Vec::with_capacity(packages.len());
    for pkg in &packages {
        if cancel.load(Ordering::Relaxed) {
            return Err(NupError::Cancelled);
        }
        roots.push(scan_dir(&pkg.root_dir, String::new(), options.keep_listings)?);
    }

    let mut dirs: Vec<FlatDir> = Vec::new();
    let mut files: Vec<FlatFile> = Vec::new();
    for root in &mut roots {
        assign_ids(root, &mut dirs, &mut files);
    }

    let dir_count = dirs.len() as u32;
    let file_count = files.len() as u64;

    let mut children_slots: Vec<u32> = Vec::new();
    for root in &roots {
        populate_children(root, dir_count, &mut dirs, &mut children_slots);
    }

    // Build NupPackage records and locate exefs_dir / romfs_dir (only if non-empty per SPEC §3.1.3)
    let mut pkg_records: Vec<NupPackage> = Vec::with_capacity(packages.len());
    for (pkg, root) in packages.iter().zip(roots.iter()) {
        let mut exefs_dir = NO_DIR;
        let mut romfs_dir = NO_DIR;
        for (name, entry) in &root.children {
            if let TreeEntry::Dir(sub) = entry {
                if name == "exefs" && dirs[sub.assigned_id as usize].has_files_recursive {
                    exefs_dir = sub.assigned_id;
                } else if name == "romfs" && dirs[sub.assigned_id as usize].has_files_recursive {
                    romfs_dir = sub.assigned_id;
                }
            }
        }
        pkg_records.push(NupPackage {
            title_id: pkg.title_id,
            root_dir: root.assigned_id,
            exefs_dir,
            romfs_dir,
            version: pkg.version,
            kind: pkg.kind,
            flags: pkg.flags,
            meta_offset: 0,
            meta_size: 0,
        });
    }

    // Intern all dir & file names up front so TOC size is exact
    let mut pool = StringPool::new();
    let dir_name_refs: Vec<(u32, u32)> = dirs.iter().map(|d| pool.intern(&d.name)).collect();
    let file_name_refs: Vec<(u32, u32)> = files.iter().map(|f| pool.intern(&f.name)).collect();

    let toc_packages_bytes = pkg_records.len() * PKG_SIZE;
    let toc_dirs_bytes = dirs.len() * DIR_SIZE;
    let toc_files_bytes = files.len() * FILE_SIZE;
    let toc_children_bytes = children_slots.len() * 4;
    let string_pool_off =
        (TOC_HEADER_SIZE + toc_packages_bytes + toc_dirs_bytes + toc_files_bytes + toc_children_bytes)
            as u64;
    let toc_size = string_pool_off + pool.data.len() as u64;
    let blob_offset = align_up(HEADER_SIZE as u64 + toc_size, EXTENT_ALIGN);

    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = File::create(output_path)?;

    // Reserve space for Superblock + TOC + alignment padding
    out.set_len(blob_offset)?;
    out.seek(SeekFrom::Start(blob_offset))?;

    let total_files = files.len();
    let total_bytes: u64 = files.iter().map(|f| f.size).sum();
    let mut processed_bytes = 0u64;
    let mut blob_cursor = blob_offset;

    // Dedup map: (sha256, uncompressed_size) -> (extent_offset, extent_size, codec)
    let mut seen: HashMap<([u8; 32], u64), (u64, u64, Codec)> = HashMap::new();
    let mut unique_extents = 0usize;
    let mut deduplicated_files = 0usize;

    for (idx, fnode) in files.iter_mut().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(NupError::Cancelled);
        }

        let sha = hash_file(&fnode.src_path, fnode.size, cancel)?;
        fnode.sha256 = sha;

        if fnode.size == 0 {
            fnode.extent_offset = 0;
            fnode.extent_size = 0;
            fnode.codec = Codec::Raw;
        } else if let Some(&(off, esz, codec)) = seen.get(&(sha, fnode.size)) {
            fnode.extent_offset = off;
            fnode.extent_size = esz;
            fnode.codec = codec;
            deduplicated_files += 1;
        } else {
            let aligned = align_up(blob_cursor, EXTENT_ALIGN);
            if aligned > blob_cursor {
                let pad = vec![0u8; (aligned - blob_cursor) as usize];
                out.seek(SeekFrom::Start(blob_cursor))?;
                out.write_all(&pad)?;
            }
            fnode.extent_offset = aligned;

            if fnode.size <= ONE_SHOT_THRESHOLD {
                let raw = fs::read(&fnode.src_path)?;
                let mut wrote_zstd = false;
                if options.use_zstd {
                    // Use Encoder with pledged source size so the zstd frame header embeds content size (SPEC §4.1)
                    let mut comp = Vec::new();
                    let mut enc = zstd::stream::write::Encoder::new(&mut comp, options.zstd_level)
                        .map_err(|e| NupError::Format(format!("zstd error: {e}")))?;
                    if fnode.size >= 1024 * 1024 {
                        let _ = enc.multithread(zstd_worker_threads());
                    }
                    enc.set_pledged_src_size(Some(fnode.size))
                        .map_err(|e| NupError::Format(format!("zstd pledge error: {e}")))?;
                    enc.write_all(&raw)?;
                    enc.finish()?;
                    if (comp.len() as u64) < fnode.size {
                        out.seek(SeekFrom::Start(aligned))?;
                        out.write_all(&comp)?;
                        fnode.extent_size = comp.len() as u64;
                        fnode.codec = Codec::Zstd;
                        wrote_zstd = true;
                    }
                }
                if !wrote_zstd {
                    out.seek(SeekFrom::Start(aligned))?;
                    out.write_all(&raw)?;
                    fnode.extent_size = fnode.size;
                    fnode.codec = Codec::Raw;
                }
            } else {
                let zstd_written = if options.use_zstd {
                    write_zstd_streaming(
                        &fnode.src_path,
                        fnode.size,
                        &mut out,
                        aligned,
                        options.zstd_level,
                        cancel,
                    )?
                } else {
                    None
                };

                if let Some(comp_size) = zstd_written {
                    fnode.extent_size = comp_size;
                    fnode.codec = Codec::Zstd;
                } else {
                    let raw_size = write_raw_streaming(&fnode.src_path, &mut out, aligned, cancel)?;
                    fnode.extent_size = raw_size;
                    fnode.codec = Codec::Raw;
                }
            }

            blob_cursor = aligned + fnode.extent_size;
            seen.insert((sha, fnode.size), (fnode.extent_offset, fnode.extent_size, fnode.codec));
            unique_extents += 1;
        }

        processed_bytes += fnode.size;
        on_progress(PackProgress {
            processed_files: idx + 1,
            total_files,
            processed_bytes,
            total_bytes,
            current_file: fnode.name.clone(),
        });
    }

    // Append per-package metadata TLV blocks after the extents
    out.seek(SeekFrom::Start(blob_cursor))?;
    for (pkg_input, pkg_rec) in packages.iter().zip(pkg_records.iter_mut()) {
        let meta_bytes = pkg_input.metadata.serialize();
        if !meta_bytes.is_empty() {
            pkg_rec.meta_offset = blob_cursor;
            pkg_rec.meta_size = meta_bytes.len() as u32;
            out.write_all(&meta_bytes)?;
            blob_cursor += meta_bytes.len() as u64;
        }
    }

    let file_size = blob_cursor;
    out.set_len(file_size)?;

    // Serialize TOC
    let mut toc = Vec::with_capacity(toc_size as usize);
    let toc_header = NupTocHeader {
        package_count: pkg_records.len() as u32,
        dir_count: dir_count as u64,
        file_count,
        string_pool_off,
        string_pool_size: pool.data.len() as u64,
    };
    toc.extend_from_slice(&toc_header.encode());
    for pkg in &pkg_records {
        toc.extend_from_slice(&pkg.encode());
    }
    for (d, &(name_off, name_len)) in dirs.iter().zip(dir_name_refs.iter()) {
        toc.extend_from_slice(
            &NupDir {
                name_off,
                name_len,
                first_child: d.first_child,
                child_count: d.child_count,
            }
            .encode(),
        );
    }
    for (f, &(name_off, name_len)) in files.iter().zip(file_name_refs.iter()) {
        toc.extend_from_slice(
            &NupFile {
                name_off,
                name_len,
                size: f.size,
                extent_offset: f.extent_offset,
                extent_size: f.extent_size,
                sha256: f.sha256,
                codec: f.codec,
                codec_flags: 0,
            }
            .encode(),
        );
    }
    for &cid in &children_slots {
        toc.extend_from_slice(&cid.to_le_bytes());
    }
    toc.extend_from_slice(&pool.data);

    debug_assert_eq!(toc.len() as u64, toc_size);

    let mut toc_hasher = Sha256::new();
    toc_hasher.update(&toc);
    let mut toc_sha256 = [0u8; 32];
    toc_sha256.copy_from_slice(&toc_hasher.finalize());

    let uuid = derive_uuid(&pkg_records);
    let superblock = NupSuperblock {
        header_size: HEADER_SIZE as u16,
        header_version: 1,
        toc_offset: HEADER_SIZE as u64,
        toc_size,
        toc_sha256,
        blob_offset,
        file_size,
        package_count: pkg_records.len() as u32,
        flags: 0,
        uuid,
    };

    out.seek(SeekFrom::Start(0))?;
    out.write_all(&superblock.encode())?;
    out.write_all(&toc)?;
    out.flush()?;

    Ok(PackStats {
        output_path: output_path.to_string_lossy().into_owned(),
        package_count: pkg_records.len(),
        total_files,
        unique_extents,
        deduplicated_files,
        uncompressed_bytes: total_bytes,
        final_file_size: file_size,
    })
}
