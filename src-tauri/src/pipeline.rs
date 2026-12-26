use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::nup::format::PackageKind;
use crate::nup::meta::{extract_npdm_title_id, PackageMetadata};
use crate::nup::packer::{pack_nup, PackOptions, PackProgress, PackStats, PackageInput};
use crate::nup::verifier::{verify_nup, NupVerifyReport};
use crate::switch::formats::{
    format_ncm_version, parse_cnmt, parse_nacp, parse_ticket, CnmtContentType, ParsedCnmt,
    ParsedNacp,
};
use crate::switch::nstool::{is_xci_path, NstoolRunner};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InspectedSwitchFile {
    pub path: String,
    pub file_name: String,
    pub file_size: u64,
    pub container_format: String, // "NSP" | "XCI"
    pub kind: PackageKind,
    pub title_id: String,
    pub base_title_id: String,
    pub version: u32,
    pub version_display: String,
    pub title_name: Option<String>,
    pub publisher: Option<String>,
    pub display_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionRequest {
    pub keys_path: String,
    pub base_path: String,
    pub update_paths: Vec<String>,
    pub dlc_paths: Vec<String>,
    pub output_path: String,
    pub temp_dir: Option<String>,
    pub compression_mode: String, // "balanced" | "fast" | "raw"
    pub verify_after_pack: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversionProgressEvent {
    pub stage: String,
    pub message: String,
    pub percent: f32,
    pub processed_files: Option<usize>,
    pub total_files: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConversionResult {
    pub stats: PackStats,
    pub verify_report: Option<NupVerifyReport>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Fast inspection of an `.nsp` or `.xci` by extracting only its tiny `.cnmt.nca` (and Control NCA if small).
pub async fn inspect_switch_file(
    file_path: &Path,
    keys_path: &Path,
    nstool: &NstoolRunner,
    cancel: &AtomicBool,
) -> Result<InspectedSwitchFile, String> {
    if !file_path.is_file() {
        return Err(format!("El archivo no existe: {}", file_path.display()));
    }
    if !keys_path.is_file() {
        return Err("Selecciona primero un archivo prod.keys válido.".into());
    }

    let file_size = fs::metadata(file_path)
        .map_err(|e| format!("Error leyendo tamaño: {e}"))?
        .len();
    let file_name = file_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "game".into());
    let is_xci = is_xci_path(file_path);

    let tree_out = nstool
        .list_container_tree(file_path, keys_path, cancel)
        .await?;

    // Find `.cnmt.nca` virtual path from `--fstree` output
    let cnmt_vpath = find_virtual_file_in_fstree(&tree_out, ".cnmt.nca", is_xci).ok_or_else(|| {
        "No se encontró archivo .cnmt.nca dentro del contenedor (¿archivo corrupto o prod.keys incompleto?)."
            .to_owned()
    })?;

    let unique_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let scratch = std::env::temp_dir().join(format!("switch2nup_inspect_{unique_id}"));
    fs::create_dir_all(&scratch).map_err(|e| format!("Error creando scratch dir: {e}"))?;
    let _guard = TempDirGuard(scratch.clone());

    let cnmt_nca_local = scratch.join("meta.cnmt.nca");
    nstool
        .extract_single_virtual_file(file_path, &cnmt_vpath, &cnmt_nca_local, keys_path, cancel)
        .await?;

    let cnmt_dir = scratch.join("cnmt_part0");
    fs::create_dir_all(&cnmt_dir).map_err(|e| format!("Error creando dir cnmt: {e}"))?;
    nstool
        .extract_nca(
            &cnmt_nca_local,
            keys_path,
            None,
            None,
            None,
            Some(&cnmt_dir),
            None,
            cancel,
            |_| {},
        )
        .await?;

    let cnmt_file = find_first_with_ext(&cnmt_dir, "cnmt")
        .ok_or_else(|| "No se pudo extraer el archivo .cnmt del NCA de metadatos.".to_owned())?;
    let cnmt_bytes = fs::read(&cnmt_file).map_err(|e| format!("Error leyendo .cnmt: {e}"))?;
    let cnmt = parse_cnmt(&cnmt_bytes)?;

    // Also try to grab Control NCA (~1 MB) to display the actual game title & version right away!
    let mut nacp_info: Option<ParsedNacp> = None;
    if let Some(ctrl_entry) = cnmt
        .contents
        .iter()
        .find(|c| c.content_type == CnmtContentType::Control)
    {
        let ctrl_name = format!("{}.nca", ctrl_entry.content_id_hex);
        if let Some(ctrl_vpath) = find_virtual_file_in_fstree(&tree_out, &ctrl_name, is_xci) {
            let ctrl_local = scratch.join(&ctrl_name);
            if nstool
                .extract_single_virtual_file(file_path, &ctrl_vpath, &ctrl_local, keys_path, cancel)
                .await
                .is_ok()
            {
                let ctrl_out = scratch.join("ctrl_part0");
                let _ = fs::create_dir_all(&ctrl_out);
                // Extract ticket if present inside container
                let (tik_local, titlekey_hex) =
                    try_extract_ticket_from_container(file_path, &tree_out, is_xci, &scratch, keys_path, nstool, cancel).await;

                if nstool
                    .extract_nca(
                        &ctrl_local,
                        keys_path,
                        tik_local.as_deref(),
                        titlekey_hex.as_deref(),
                        None,
                        Some(&ctrl_out),
                        None,
                        cancel,
                        |_| {},
                    )
                    .await
                    .is_ok()
                {
                    let nacp_path = ctrl_out.join("control.nacp");
                    if let Ok(bytes) = fs::read(&nacp_path) {
                        nacp_info = parse_nacp(&bytes).ok();
                    }
                }
            }
        }
    }

    Ok(InspectedSwitchFile {
        path: file_path.to_string_lossy().into_owned(),
        file_name,
        file_size,
        container_format: if is_xci { "XCI".into() } else { "NSP".into() },
        kind: cnmt.kind,
        title_id: format!("{:016x}", cnmt.title_id),
        base_title_id: format!("{:016x}", cnmt.application_id),
        version: cnmt.version,
        version_display: format_ncm_version(cnmt.version),
        title_name: nacp_info.as_ref().and_then(|n| n.default_title.clone()),
        publisher: nacp_info.as_ref().and_then(|n| n.default_publisher.clone()),
        display_version: nacp_info.as_ref().and_then(|n| n.display_version.clone()),
    })
}

async fn try_extract_ticket_from_container(
    container_path: &Path,
    tree_out: &str,
    is_xci: bool,
    scratch: &Path,
    keys_path: &Path,
    nstool: &NstoolRunner,
    cancel: &AtomicBool,
) -> (Option<PathBuf>, Option<String>) {
    if let Some(tik_vpath) = find_virtual_file_in_fstree(tree_out, ".tik", is_xci) {
        let tik_local = scratch.join("ticket.tik");
        if nstool
            .extract_single_virtual_file(container_path, &tik_vpath, &tik_local, keys_path, cancel)
            .await
            .is_ok()
        {
            let tk = fs::read(&tik_local)
                .ok()
                .and_then(|b| parse_ticket(&b).ok())
                .and_then(|t| t.titlekey_hex);
            return (Some(tik_local), tk);
        }
    }
    (None, None)
}

/// Run the full conversion pipeline: Base + Updates + DLCs -> single verified `.nup` file.
pub async fn run_conversion<FP, FL>(
    req: ConversionRequest,
    nstool: &NstoolRunner,
    cancel: &AtomicBool,
    mut on_progress: FP,
    mut on_log: FL,
) -> Result<ConversionResult, String>
where
    FP: FnMut(ConversionProgressEvent),
    FL: FnMut(String),
{
    let keys_path = PathBuf::from(&req.keys_path);
    let base_path = PathBuf::from(&req.base_path);
    let output_path = PathBuf::from(&req.output_path);

    if !keys_path.is_file() {
        return Err("El archivo prod.keys no existe o no es accesible.".into());
    }
    if !base_path.is_file() {
        return Err("El archivo del juego base no existe.".into());
    }

    on_progress(ConversionProgressEvent {
        stage: "validating".into(),
        message: "Validando archivos y espacio disponible...".into(),
        percent: 2.0,
        processed_files: None,
        total_files: None,
    });

    // Determine temp working directory:
    // Prefer user's custom temp_dir, otherwise place a hidden workdir right next to the output
    // .nup file (avoids filling Linux tmpfs /tmp RAM disks when converting 10-30 GB games!).
    let temp_root = match req.temp_dir.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(custom) => PathBuf::from(custom),
        None => output_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
            .map(Path::to_path_buf)
            .unwrap_or_else(std::env::temp_dir),
    };
    let unique_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let work_dir = temp_root.join(format!(".switch2nup_work_{unique_id}"));
    fs::create_dir_all(&work_dir)
        .map_err(|e| format!("No se pudo crear carpeta temporal en {}: {e}", work_dir.display()))?;
    let _temp_guard = TempDirGuard(work_dir.clone());
    on_log(format!("Carpeta temporal de trabajo: {}", work_dir.display()));

    // Disk space sanity check before starting heavy extraction
    let mut total_input_bytes = fs::metadata(&base_path).map(|m| m.len()).unwrap_or(0);
    for p in req.update_paths.iter().chain(req.dlc_paths.iter()) {
        total_input_bytes += fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    }
    if let Ok(avail) = fs2::available_space(&work_dir) {
        let recommended = total_input_bytes.saturating_mul(2);
        if avail < total_input_bytes {
            return Err(format!(
                "Espacio insuficiente en {} ({:.2} GiB libres, se necesitan al menos ~{:.2} GiB). Selecciona otra carpeta temporal o de salida con más espacio.",
                work_dir.display(),
                avail as f64 / (1024.0 * 1024.0 * 1024.0),
                recommended as f64 / (1024.0 * 1024.0 * 1024.0),
            ));
        } else if avail < recommended {
            on_log(format!(
                "Advertencia: espacio libre en temporales ({:.2} GiB) ajustado para {:.2} GiB de entrada.",
                avail as f64 / (1024.0 * 1024.0 * 1024.0),
                total_input_bytes as f64 / (1024.0 * 1024.0 * 1024.0),
            ));
        }
    }

    let mut nup_packages: Vec<PackageInput> = Vec::new();

    // =========================================================================
    // 1. BASE GAME EXTRACTION
    // =========================================================================
    on_progress(ConversionProgressEvent {
        stage: "extract_base".into(),
        message: format!(
            "Extrayendo contenedor base ({})...",
            base_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        ),
        percent: 8.0,
        processed_files: None,
        total_files: None,
    });

    let base_raw_dir = work_dir.join("raw_base");
    nstool
        .extract_container(&base_path, &base_raw_dir, &keys_path, cancel, &mut on_log)
        .await?;

    let base_tickets = scan_tickets(&base_raw_dir);
    let base_cnmts = extract_all_cnmts(&base_raw_dir, &keys_path, &base_tickets, nstool, cancel, &mut on_log).await?;
    let base_cnmt = base_cnmts
        .iter()
        .find(|c| c.kind == PackageKind::Base)
        .or_else(|| base_cnmts.first())
        .ok_or_else(|| "No se encontró CNMT válido dentro del juego base.".to_owned())?
        .clone();

    let base_program_nca = locate_nca_by_type(&base_raw_dir, &base_cnmt, CnmtContentType::Program)
        .ok_or_else(|| "No se encontró el NCA Program del juego base.".to_owned())?;

    on_progress(ConversionProgressEvent {
        stage: "decrypt_base".into(),
        message: format!(
            "Descifrando juego base (Title ID {:016x})...",
            base_cnmt.title_id
        ),
        percent: 20.0,
        processed_files: None,
        total_files: None,
    });

    let base_pkg_dir = work_dir.join("pkg_base");
    let base_exefs = base_pkg_dir.join("exefs");
    let base_romfs = base_pkg_dir.join("romfs");
    fs::create_dir_all(&base_exefs).map_err(|e| e.to_string())?;
    fs::create_dir_all(&base_romfs).map_err(|e| e.to_string())?;

    let (base_tik, base_tk) =
        resolve_ticket_for_nca(&base_program_nca, &keys_path, &base_tickets, nstool, cancel).await;

    nstool
        .extract_nca(
            &base_program_nca,
            &keys_path,
            base_tik.as_deref(),
            base_tk.as_deref(),
            None,
            Some(&base_exefs),
            Some(&base_romfs),
            cancel,
            &mut on_log,
        )
        .await?;

    let mut base_meta = PackageMetadata {
        source_dump: Some(
            base_path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        ),
        ..Default::default()
    };

    // Extract Control NCA metadata (title name, publisher, icons, display version)
    if let Some(ctrl_nca) = locate_nca_by_type(&base_raw_dir, &base_cnmt, CnmtContentType::Control)
    {
        let ctrl_dir = work_dir.join("ctrl_base");
        let _ = fs::create_dir_all(&ctrl_dir);
        let (ctik, ctk) =
            resolve_ticket_for_nca(&ctrl_nca, &keys_path, &base_tickets, nstool, cancel).await;
        if nstool
            .extract_nca(
                &ctrl_nca,
                &keys_path,
                ctik.as_deref(),
                ctk.as_deref(),
                None,
                Some(&ctrl_dir),
                None,
                cancel,
                &mut on_log,
            )
            .await
            .is_ok()
        {
            populate_metadata_from_control_dir(&ctrl_dir, &mut base_meta);
        }
    }

    // Prefer Title ID from main.npdm if present, otherwise CNMT
    let base_tid = fs::read(base_exefs.join("main.npdm"))
        .ok()
        .and_then(|b| extract_npdm_title_id(&b))
        .unwrap_or(base_cnmt.title_id);

    nup_packages.push(PackageInput {
        kind: PackageKind::Base,
        title_id: base_tid,
        version: base_cnmt.version,
        flags: 0,
        root_dir: base_pkg_dir,
        metadata: base_meta,
    });

    // Free raw base container files immediately if no updates need `--basenca`
    if req.update_paths.is_empty() {
        let _ = fs::remove_dir_all(&base_raw_dir);
    }

    // =========================================================================
    // 2. UPDATES EXTRACTION (WITH --basenca FOR BKTR PATCHING)
    // =========================================================================
    let update_total = req.update_paths.len();
    for (idx, upd_str) in req.update_paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Operación cancelada por el usuario".into());
        }
        let upd_path = PathBuf::from(upd_str);
        if !upd_path.is_file() {
            return Err(format!("Archivo de update no encontrado: {upd_str}"));
        }

        let step_pct = 35.0 + (20.0 * (idx as f32 / update_total.max(1) as f32));
        on_progress(ConversionProgressEvent {
            stage: "extract_update".into(),
            message: format!(
                "Extrayendo y aplicando Update {}/{} ({})...",
                idx + 1,
                update_total,
                upd_path.file_name().unwrap_or_default().to_string_lossy()
            ),
            percent: step_pct,
            processed_files: None,
            total_files: None,
        });

        let upd_raw_dir = work_dir.join(format!("raw_upd_{idx}"));
        nstool
            .extract_container(&upd_path, &upd_raw_dir, &keys_path, cancel, &mut on_log)
            .await?;

        let upd_tickets = scan_tickets(&upd_raw_dir);
        let upd_cnmts = extract_all_cnmts(&upd_raw_dir, &keys_path, &upd_tickets, nstool, cancel, &mut on_log).await?;
        let upd_cnmt = upd_cnmts
            .iter()
            .find(|c| c.kind == PackageKind::Update)
            .or_else(|| upd_cnmts.first())
            .ok_or_else(|| format!("No se encontró CNMT válido en el update: {upd_str}"))?;

        let upd_prog_nca = locate_nca_by_type(&upd_raw_dir, upd_cnmt, CnmtContentType::Program)
            .ok_or_else(|| format!("No se encontró NCA Program en el update: {upd_str}"))?;

        let upd_pkg_dir = work_dir.join(format!("pkg_upd_{idx}"));
        let upd_exefs = upd_pkg_dir.join("exefs");
        let upd_romfs = upd_pkg_dir.join("romfs");
        fs::create_dir_all(&upd_exefs).map_err(|e| e.to_string())?;
        fs::create_dir_all(&upd_romfs).map_err(|e| e.to_string())?;

        let (utik, utk) =
            resolve_ticket_for_nca(&upd_prog_nca, &keys_path, &upd_tickets, nstool, cancel).await;

        nstool
            .extract_nca(
                &upd_prog_nca,
                &keys_path,
                utik.as_deref(),
                utk.as_deref(),
                Some(&base_program_nca),
                Some(&upd_exefs),
                Some(&upd_romfs),
                cancel,
                &mut on_log,
            )
            .await?;

        let mut upd_meta = PackageMetadata {
            source_dump: Some(
                upd_path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
            ..Default::default()
        };

        // If the update ships a newer Control NCA, extract display_version & refresh base app metadata
        if let Some(ctrl_nca) = locate_nca_by_type(&upd_raw_dir, upd_cnmt, CnmtContentType::Control)
        {
            let ctrl_dir = work_dir.join(format!("ctrl_upd_{idx}"));
            let _ = fs::create_dir_all(&ctrl_dir);
            let (ctik, ctk) =
                resolve_ticket_for_nca(&ctrl_nca, &keys_path, &upd_tickets, nstool, cancel).await;
            if nstool
                .extract_nca(
                    &ctrl_nca,
                    &keys_path,
                    ctik.as_deref(),
                    ctk.as_deref(),
                    None,
                    Some(&ctrl_dir),
                    None,
                    cancel,
                    &mut on_log,
                )
                .await
                .is_ok()
            {
                let mut ctrl_meta = PackageMetadata::default();
                populate_metadata_from_control_dir(&ctrl_dir, &mut ctrl_meta);
                upd_meta.display_version = ctrl_meta.display_version.clone();
                // Also update base's display_version / icon / title if missing or newer
                if let Some(base_pkg) = nup_packages.first_mut() {
                    if let Some(dv) = ctrl_meta.display_version {
                        base_pkg.metadata.display_version = Some(dv);
                    }
                    if base_pkg.metadata.title_name.is_none() {
                        base_pkg.metadata.title_name = ctrl_meta.title_name;
                    }
                    if base_pkg.metadata.icon.is_none() {
                        base_pkg.metadata.icon = ctrl_meta.icon;
                    }
                }
            }
        }

        nup_packages.push(PackageInput {
            kind: PackageKind::Update,
            title_id: upd_cnmt.title_id,
            version: upd_cnmt.version,
            flags: 0,
            root_dir: upd_pkg_dir,
            metadata: upd_meta,
        });

        // Clean up raw update NCAs right away to minimize peak disk usage
        let _ = fs::remove_dir_all(&upd_raw_dir);
    }

    // All updates applied: base raw container is no longer needed
    let _ = fs::remove_dir_all(&base_raw_dir);

    // =========================================================================
    // 3. DLC (ADDON) EXTRACTION
    // =========================================================================
    let dlc_total = req.dlc_paths.len();
    for (idx, dlc_str) in req.dlc_paths.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Operación cancelada por el usuario".into());
        }
        let dlc_path = PathBuf::from(dlc_str);
        if !dlc_path.is_file() {
            return Err(format!("Archivo DLC no encontrado: {dlc_str}"));
        }

        let step_pct = 55.0 + (15.0 * (idx as f32 / dlc_total.max(1) as f32));
        on_progress(ConversionProgressEvent {
            stage: "extract_dlc".into(),
            message: format!(
                "Extrayendo DLC {}/{} ({})...",
                idx + 1,
                dlc_total,
                dlc_path.file_name().unwrap_or_default().to_string_lossy()
            ),
            percent: step_pct,
            processed_files: None,
            total_files: None,
        });

        let dlc_raw_dir = work_dir.join(format!("raw_dlc_{idx}"));
        nstool
            .extract_container(&dlc_path, &dlc_raw_dir, &keys_path, cancel, &mut on_log)
            .await?;

        let dlc_tickets = scan_tickets(&dlc_raw_dir);
        let dlc_cnmts = extract_all_cnmts(&dlc_raw_dir, &keys_path, &dlc_tickets, nstool, cancel, &mut on_log).await?;

        for (sub_i, dlc_cnmt) in dlc_cnmts.iter().enumerate() {
            let dlc_pkg_dir = work_dir.join(format!("pkg_dlc_{idx}_{sub_i}"));
            let dlc_romfs = dlc_pkg_dir.join("romfs");
            fs::create_dir_all(&dlc_romfs).map_err(|e| e.to_string())?;

            // DLCs typically hold a Data NCA whose partition 0 is RomFS (some unlock-only DLCs have no Data NCA)
            if let Some(data_nca) =
                locate_nca_by_type(&dlc_raw_dir, dlc_cnmt, CnmtContentType::Data)
            {
                let (dtik, dtk) =
                    resolve_ticket_for_nca(&data_nca, &keys_path, &dlc_tickets, nstool, cancel)
                        .await;
                nstool
                    .extract_nca(
                        &data_nca,
                        &keys_path,
                        dtik.as_deref(),
                        dtk.as_deref(),
                        None,
                        Some(&dlc_romfs),
                        None,
                        cancel,
                        &mut on_log,
                    )
                    .await?;
            } else {
                on_log(format!(
                    "DLC {:016x} no contiene NCA de datos (DLC de desbloqueo), se registrará igualmente en el NUP.",
                    dlc_cnmt.title_id
                ));
            }

            let dlc_meta = PackageMetadata {
                source_dump: Some(
                    dlc_path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                ),
                ..Default::default()
            };

            nup_packages.push(PackageInput {
                kind: PackageKind::Addon,
                title_id: dlc_cnmt.title_id,
                version: dlc_cnmt.version,
                flags: 0,
                root_dir: dlc_pkg_dir,
                metadata: dlc_meta,
            });
        }

        // Clean up raw DLC NCAs immediately after extraction
        let _ = fs::remove_dir_all(&dlc_raw_dir);
    }

    // =========================================================================
    // 4. PACK INTO SINGLE .NUP CONTAINER
    // =========================================================================
    on_progress(ConversionProgressEvent {
        stage: "packing".into(),
        message: "Empaquetando archivos en contenedor .nup (Zstd + deduplicación)...".into(),
        percent: 70.0,
        processed_files: None,
        total_files: None,
    });

    let pack_opts = match req.compression_mode.as_str() {
        "raw" => PackOptions {
            use_zstd: false,
            zstd_level: 0,
            keep_listings: false,
        },
        "fast" => PackOptions {
            use_zstd: true,
            zstd_level: 1,
            keep_listings: false,
        },
        _ => PackOptions {
            use_zstd: true,
            zstd_level: 3,
            keep_listings: false,
        },
    };

    let stats = pack_nup(
        &output_path,
        nup_packages,
        &pack_opts,
        cancel,
        |p: PackProgress| {
            let ratio = if p.total_bytes > 0 {
                p.processed_bytes as f32 / p.total_bytes as f32
            } else if p.total_files > 0 {
                p.processed_files as f32 / p.total_files as f32
            } else {
                1.0
            };
            let pct = 70.0 + ratio * (if req.verify_after_pack { 22.0 } else { 28.0 });
            on_progress(ConversionProgressEvent {
                stage: "packing".into(),
                message: format!(
                    "Empaquetando ({}/{}): {}",
                    p.processed_files, p.total_files, p.current_file
                ),
                percent: pct.min(98.0),
                processed_files: Some(p.processed_files),
                total_files: Some(p.total_files),
            });
        },
    )
    .map_err(|e| format!("Error empaquetando .nup: {e}"))?;

    // =========================================================================
    // 5. VERIFY OUTPUT .NUP
    // =========================================================================
    let verify_report = if req.verify_after_pack {
        on_progress(ConversionProgressEvent {
            stage: "verifying".into(),
            message: "Verificando integridad del archivo .nup (TOC + SHA-256)...".into(),
            percent: 94.0,
            processed_files: None,
            total_files: None,
        });
        let report =
            verify_nup(&output_path, true).map_err(|e| format!("Falló la verificación .nup: {e}"))?;
        on_log(format!(
            "Verificación exitosa: {} paquetes, {} archivos, UUID {}",
            report.package_count, report.file_count, report.uuid_hex
        ));
        Some(report)
    } else {
        None
    };

    on_progress(ConversionProgressEvent {
        stage: "done".into(),
        message: "Conversión completada y temporales eliminados.".into(),
        percent: 100.0,
        processed_files: Some(stats.total_files),
        total_files: Some(stats.total_files),
    });

    Ok(ConversionResult {
        stats,
        verify_report,
    })
}

fn find_virtual_file_in_fstree(fstree: &str, suffix: &str, is_xci: bool) -> Option<String> {
    let suffix_lower = suffix.to_ascii_lowercase();
    let mut current_dir = String::new();

    for raw in fstree.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Track directory headers in nstool --fstree output (e.g., `/secure/` or `secure/`)
        if trimmed.ends_with('/') {
            let dir_clean = trimmed.trim_matches('/').to_owned();
            if !dir_clean.is_empty() {
                current_dir = dir_clean;
            }
            continue;
        }
        // Strip leading tree drawing / indentation chars
        let candidate = trimmed
            .trim_start_matches([' ', '\t', '|', '+', '-', '├', '└', '─', '│'])
            .trim();
        // If line has size or extra columns separated by whitespace, take the token ending with suffix
        let token = candidate
            .split_whitespace()
            .find(|tok| tok.to_ascii_lowercase().ends_with(&suffix_lower))
            .unwrap_or(candidate);

        if token.to_ascii_lowercase().ends_with(&suffix_lower) {
            let clean = token.trim_start_matches('/');
            if clean.contains('/') {
                return Some(format!("/{clean}"));
            }
            if is_xci {
                let dir = if current_dir.is_empty() {
                    "secure"
                } else {
                    current_dir.as_str()
                };
                return Some(format!("/{dir}/{clean}"));
            }
            return Some(format!("/{clean}"));
        }
    }
    None
}

fn find_first_with_ext(dir: &Path, ext: &str) -> Option<PathBuf> {
    for entry in WalkDir::new(dir).into_iter().flatten() {
        if entry.file_type().is_file() {
            if let Some(e) = entry.path().extension().and_then(|s| s.to_str()) {
                if e.eq_ignore_ascii_case(ext) {
                    return Some(entry.into_path());
                }
            }
        }
    }
    None
}

struct TicketStore {
    by_rights_id: HashMap<String, (PathBuf, Option<String>)>,
    first: Option<(PathBuf, Option<String>)>,
}

fn scan_tickets(dir: &Path) -> TicketStore {
    let mut store = TicketStore {
        by_rights_id: HashMap::new(),
        first: None,
    };
    for entry in WalkDir::new(dir).into_iter().flatten() {
        if entry.file_type().is_file() {
            let is_tik = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("tik"))
                .unwrap_or(false);
            if !is_tik {
                continue;
            }
            let path = entry.into_path();
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(parsed) = parse_ticket(&bytes) {
                    let pair = (path.clone(), parsed.titlekey_hex);
                    if store.first.is_none() {
                        store.first = Some(pair.clone());
                    }
                    store.by_rights_id.insert(parsed.rights_id_hex, pair);
                }
            }
        }
    }
    store
}

async fn resolve_ticket_for_nca(
    nca_path: &Path,
    keys_path: &Path,
    tickets: &TicketStore,
    nstool: &NstoolRunner,
    cancel: &AtomicBool,
) -> (Option<PathBuf>, Option<String>) {
    if let Ok(info) = nstool
        .inspect_nca(nca_path, keys_path, None, None, cancel)
        .await
    {
        if let Some(rid) = info.rights_id {
            if let Some((tik_path, tk)) = tickets.by_rights_id.get(&rid) {
                return (Some(tik_path.clone()), tk.clone());
            }
            if let Some((tik_path, tk)) = &tickets.first {
                return (Some(tik_path.clone()), tk.clone());
            }
        }
    }
    (None, None)
}

async fn extract_all_cnmts<F>(
    raw_dir: &Path,
    keys_path: &Path,
    tickets: &TicketStore,
    nstool: &NstoolRunner,
    cancel: &AtomicBool,
    on_log: &mut F,
) -> Result<Vec<ParsedCnmt>, String>
where
    F: FnMut(String),
{
    let mut results = Vec::new();
    let mut idx = 0usize;

    for entry in WalkDir::new(raw_dir).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.ends_with(".cnmt.nca") {
            continue;
        }
        let out_dir = raw_dir.join(format!("_cnmt_extracted_{idx}"));
        idx += 1;
        fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
        let (tik, tk) =
            resolve_ticket_for_nca(entry.path(), keys_path, tickets, nstool, cancel).await;
        nstool
            .extract_nca(
                entry.path(),
                keys_path,
                tik.as_deref(),
                tk.as_deref(),
                None,
                Some(&out_dir),
                None,
                cancel,
                &mut *on_log,
            )
            .await?;

        if let Some(cnmt_path) = find_first_with_ext(&out_dir, "cnmt") {
            let bytes = fs::read(&cnmt_path).map_err(|e| e.to_string())?;
            if let Ok(parsed) = parse_cnmt(&bytes) {
                results.push(parsed);
            }
        }
    }

    Ok(results)
}

fn locate_nca_by_type(
    raw_dir: &Path,
    cnmt: &ParsedCnmt,
    target_type: CnmtContentType,
) -> Option<PathBuf> {
    for entry in &cnmt.contents {
        if entry.content_type == target_type {
            let expected = format!("{}.nca", entry.content_id_hex);
            for file in WalkDir::new(raw_dir).into_iter().flatten() {
                if file.file_type().is_file()
                    && file
                        .file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&expected)
                {
                    return Some(file.into_path());
                }
            }
        }
    }
    None
}

fn populate_metadata_from_control_dir(ctrl_dir: &Path, meta: &mut PackageMetadata) {
    let nacp_path = ctrl_dir.join("control.nacp");
    if let Ok(bytes) = fs::read(&nacp_path) {
        if let Ok(parsed) = parse_nacp(&bytes) {
            meta.title_name = parsed.default_title;
            meta.publisher = parsed.default_publisher;
            meta.display_version = parsed.display_version;
            meta.localized_titles = parsed.localized_titles;
        }
        meta.nacp = Some(bytes);
    }

    // Standard Switch icons inside Control RomFS: icon_AmericanEnglish.dat, icon_Spanish.dat, etc.
    let icon_map: &[(&str, &str)] = &[
        ("icon_AmericanEnglish.dat", "en-us"),
        ("icon_BritishEnglish.dat", "en-gb"),
        ("icon_Japanese.dat", "ja"),
        ("icon_French.dat", "fr"),
        ("icon_German.dat", "de"),
        ("icon_LatinAmericanSpanish.dat", "es-419"),
        ("icon_Spanish.dat", "es"),
        ("icon_Italian.dat", "it"),
        ("icon_Dutch.dat", "nl"),
        ("icon_CanadianFrench.dat", "fr-ca"),
        ("icon_Portuguese.dat", "pt"),
        ("icon_Russian.dat", "ru"),
        ("icon_Korean.dat", "ko"),
        ("icon_TraditionalChinese.dat", "zh-hant"),
        ("icon_SimplifiedChinese.dat", "zh-hans"),
        ("icon_BrazilianPortuguese.dat", "pt-br"),
    ];

    for &(filename, lang) in icon_map {
        let p = ctrl_dir.join(filename);
        if let Ok(bytes) = fs::read(&p) {
            if !bytes.is_empty() {
                if meta.icon.is_none() {
                    meta.icon = Some(bytes.clone());
                }
                meta.localized_icons.insert(lang.to_owned(), bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_virtual_file_parses_nsp_and_xci_trees() {
        let nsp_tree = "\
/
  01001234567800000000000000000001.tik
  abcdef0123456789abcdef0123456789.cnmt.nca
  11111111111111111111111111111111.nca
";
        assert_eq!(
            find_virtual_file_in_fstree(nsp_tree, ".cnmt.nca", false).as_deref(),
            Some("/abcdef0123456789abcdef0123456789.cnmt.nca")
        );
        assert_eq!(
            find_virtual_file_in_fstree(nsp_tree, ".tik", false).as_deref(),
            Some("/01001234567800000000000000000001.tik")
        );

        let xci_tree = "\
/
  update/
    00000000000000000000000000000000.nca
  secure/
    fedcba9876543210fedcba9876543210.cnmt.nca
    22222222222222222222222222222222.nca
";
        assert_eq!(
            find_virtual_file_in_fstree(xci_tree, ".cnmt.nca", true).as_deref(),
            Some("/secure/fedcba9876543210fedcba9876543210.cnmt.nca")
        );
    }

    #[tokio::test]
    async fn nstool_sidecar_is_located_and_executes() {
        let runner = NstoolRunner::locate().expect("bundled nstool should be found");
        let ver = runner
            .version_string()
            .await
            .expect("nstool --help should succeed");
        assert!(ver.contains("NSTool"), "unexpected version output: {ver}");
    }
}
