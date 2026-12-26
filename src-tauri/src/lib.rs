pub mod nup;
pub mod pipeline;
pub mod switch;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::nup::verifier::{verify_nup, NupVerifyReport};
use crate::pipeline::{
    inspect_switch_file, run_conversion, ConversionProgressEvent, ConversionRequest,
    ConversionResult, InspectedSwitchFile,
};
use crate::switch::nstool::NstoolRunner;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub keys_path: Option<String>,
    pub output_dir: Option<String>,
    pub temp_dir: Option<String>,
    pub compression_mode: String,
    pub verify_after_pack: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        let auto_keys = dirs::home_dir()
            .map(|h| h.join(".switch").join("prod.keys"))
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned());
        Self {
            keys_path: auto_keys,
            output_dir: None,
            temp_dir: None,
            compression_mode: "balanced".into(),
            verify_after_pack: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppBootstrapState {
    pub settings: AppSettings,
    pub keys_valid: bool,
    pub nstool_available: bool,
    pub nstool_version: Option<String>,
    pub nstool_error: Option<String>,
}

pub struct AppRuntime {
    pub cancel_flag: Arc<AtomicBool>,
    pub is_running: Arc<AtomicBool>,
}

impl Default for AppRuntime {
    fn default() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
            is_running: Arc::new(AtomicBool::new(false)),
        }
    }
}

fn settings_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|c| c.join("switch2nup").join("settings.json"))
}

fn load_settings_from_disk() -> AppSettings {
    if let Some(path) = settings_file_path() {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&raw) {
                if parsed.keys_path.is_none() {
                    parsed.keys_path = AppSettings::default().keys_path;
                }
                return parsed;
            }
        }
    }
    AppSettings::default()
}

fn persist_settings_to_disk(settings: &AppSettings) -> Result<(), String> {
    let path = settings_file_path().ok_or("No se pudo determinar el directorio de configuración")?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Error creando dir config: {e}"))?;
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Error serializando configuración: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Error guardando configuración: {e}"))
}

fn check_keys_file(path: &str) -> Result<usize, String> {
    let content =
        fs::read_to_string(path).map_err(|e| format!("No se pudo leer prod.keys: {e}"))?;
    let mut key_count = 0usize;
    let mut has_header_key = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty() && !v.is_empty() && v.chars().all(|c| c.is_ascii_hexdigit()) {
                key_count += 1;
                if k == "header_key" || k == "nca_header_key" || k == "header_key_source" {
                    has_header_key = true;
                }
            }
        }
    }

    if key_count == 0 {
        return Err("El archivo no contiene claves válidas en formato clave = hex.".into());
    }
    if !has_header_key {
        return Err("El archivo prod.keys no parece contener header_key / header_key_source.".into());
    }
    Ok(key_count)
}

#[tauri::command]
async fn get_bootstrap_state() -> AppBootstrapState {
    let settings = load_settings_from_disk();
    let keys_valid = settings
        .keys_path
        .as_deref()
        .map(|p| check_keys_file(p).is_ok())
        .unwrap_or(false);

    match NstoolRunner::locate() {
        Ok(runner) => match runner.version_string().await {
            Ok(ver) => AppBootstrapState {
                settings,
                keys_valid,
                nstool_available: true,
                nstool_version: Some(ver),
                nstool_error: None,
            },
            Err(e) => AppBootstrapState {
                settings,
                keys_valid,
                nstool_available: false,
                nstool_version: None,
                nstool_error: Some(e),
            },
        },
        Err(e) => AppBootstrapState {
            settings,
            keys_valid,
            nstool_available: false,
            nstool_version: None,
            nstool_error: Some(e),
        },
    }
}

#[tauri::command]
fn save_settings(settings: AppSettings) -> Result<(), String> {
    persist_settings_to_disk(&settings)
}

#[tauri::command]
fn validate_keys_file(path: String) -> Result<usize, String> {
    check_keys_file(&path)
}

#[tauri::command]
async fn inspect_file(
    file_path: String,
    keys_path: String,
) -> Result<InspectedSwitchFile, String> {
    let runner = NstoolRunner::locate()?;
    let cancel = AtomicBool::new(false);
    inspect_switch_file(
        &PathBuf::from(file_path),
        &PathBuf::from(keys_path),
        &runner,
        &cancel,
    )
    .await
}

#[tauri::command]
async fn start_conversion(
    app: AppHandle,
    state: State<'_, AppRuntime>,
    request: ConversionRequest,
) -> Result<ConversionResult, String> {
    if state
        .is_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("Ya hay una conversión en curso.".into());
    }

    state.cancel_flag.store(false, Ordering::SeqCst);
    let cancel_flag = Arc::clone(&state.cancel_flag);
    let is_running = Arc::clone(&state.is_running);

    let runner = match NstoolRunner::locate() {
        Ok(r) => r,
        Err(e) => {
            is_running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };

    let app_progress = app.clone();
    let app_log = app.clone();

    let result = run_conversion(
        request,
        &runner,
        &cancel_flag,
        move |evt: ConversionProgressEvent| {
            let _ = app_progress.emit("conversion-progress", evt);
        },
        move |line: String| {
            let _ = app_log.emit("conversion-log", line);
        },
    )
    .await;

    is_running.store(false, Ordering::SeqCst);
    result
}

#[tauri::command]
fn cancel_conversion(state: State<'_, AppRuntime>) {
    state.cancel_flag.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn verify_nup_file(path: String, deep: bool) -> Result<NupVerifyReport, String> {
    let p = PathBuf::from(path);
    tokio::task::spawn_blocking(move || verify_nup(&p, deep).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("Error de hilo al verificar: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(AppRuntime::default())
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_state,
            save_settings,
            validate_keys_file,
            inspect_file,
            start_conversion,
            cancel_conversion,
            verify_nup_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Switch2NUP");
}
