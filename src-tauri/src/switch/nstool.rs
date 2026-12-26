use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct NstoolRunner {
    pub binary_path: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct NcaInfo {
    pub content_type: Option<String>,
    pub program_id: Option<u64>,
    pub rights_id: Option<String>,
    pub part0_format: Option<String>,
    pub part1_format: Option<String>,
}

impl NstoolRunner {
    /// Locate the bundled `nstool` binary across AppImage, macOS bundle, Windows, dev tree, or PATH.
    pub fn locate() -> Result<Self, String> {
        let target_triple = current_target_triple();
        let exe_ext = if cfg!(target_os = "windows") { ".exe" } else { "" };
        let plain_name = format!("nstool{exe_ext}");
        let triple_name = format!("nstool-{target_triple}{exe_ext}");
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                // Bundled sidecar (AppImage / macOS .app / Windows installer / release build)
                candidates.push(dir.join(&plain_name));
                candidates.push(dir.join(&triple_name));
                // Cargo dev/test executable lives under src-tauri/target/<profile>/...
                for ancestor in dir.ancestors().take(4) {
                    candidates.push(ancestor.join("binaries").join(&triple_name));
                }
            }
        }

        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join("src-tauri").join("binaries").join(&triple_name));
            candidates.push(cwd.join("binaries").join(&triple_name));
        }

        for path in candidates {
            if path.is_file() {
                return Ok(Self { binary_path: path });
            }
        }

        // Last resort: check PATH
        let locator = if cfg!(target_os = "windows") {
            "where"
        } else {
            "which"
        };
        if let Ok(output) = std::process::Command::new(locator).arg("nstool").output() {
            if output.status.success() {
                let p = String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_owned();
                if !p.is_empty() {
                    return Ok(Self {
                        binary_path: PathBuf::from(p),
                    });
                }
            }
        }

        Err(format!(
            "No se encontró el binario 'nstool' para {target_triple}. Ejecuta scripts/fetch-nstool.sh."
        ))
    }

    pub async fn version_string(&self) -> Result<String, String> {
        let mut cmd = Command::new(&self.binary_path);
        cmd.arg("--help");
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let out = cmd
            .output()
            .await
            .map_err(|e| format!("Error ejecutando nstool: {e}"))?;
        let text = String::from_utf8_lossy(&out.stdout);
        let first = text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("nstool")
            .trim()
            .to_owned();
        Ok(first)
    }

    /// Execute `nstool` with cancellation support and streaming log callback.
    pub async fn run<F>(
        &self,
        args: &[String],
        cancel: &AtomicBool,
        mut on_log: F,
    ) -> Result<String, String>
    where
        F: FnMut(String),
    {
        let mut cmd = Command::new(&self.binary_path);
        cmd.args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("No se pudo lanzar nstool: {e}"))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let mut out_lines = Vec::new();
        let mut err_lines = Vec::new();

        let mut stdout_reader = stdout.map(|s| BufReader::new(s).lines());
        let mut stderr_reader = stderr.map(|s| BufReader::new(s).lines());

        let mut stdout_done = stdout_reader.is_none();
        let mut stderr_done = stderr_reader.is_none();

        let mut tick = tokio::time::interval(std::time::Duration::from_millis(120));

        while !stdout_done || !stderr_done {
            tokio::select! {
                _ = tick.tick() => {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = child.kill().await;
                        return Err("Operación cancelada por el usuario".into());
                    }
                }
                line = async {
                    if let Some(ref mut r) = stdout_reader {
                        r.next_line().await
                    } else {
                        std::future::pending().await
                    }
                }, if !stdout_done => {
                    match line {
                        Ok(Some(l)) => {
                            on_log(l.clone());
                            out_lines.push(l);
                        }
                        _ => stdout_done = true,
                    }
                }
                line = async {
                    if let Some(ref mut r) = stderr_reader {
                        r.next_line().await
                    } else {
                        std::future::pending().await
                    }
                }, if !stderr_done => {
                    match line {
                        Ok(Some(l)) => {
                            on_log(l.clone());
                            err_lines.push(l);
                        }
                        _ => stderr_done = true,
                    }
                }
            }
        }

        let status = child
            .wait()
            .await
            .map_err(|e| format!("Error esperando nstool: {e}"))?;

        let combined_out = out_lines.join("\n");
        if !status.success() {
            let err_summary = if !err_lines.is_empty() {
                err_lines
                    .iter()
                    .rev()
                    .take(12)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                out_lines
                    .iter()
                    .rev()
                    .take(12)
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            return Err(format!(
                "nstool falló (código {:?}):\n{}",
                status.code(),
                err_summary.trim()
            ));
        }

        Ok(combined_out)
    }

    /// List virtual filesystem tree inside an `.nsp` or `.xci` without extracting.
    pub async fn list_container_tree(
        &self,
        container_path: &Path,
        keys_path: &Path,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let is_xci = is_xci_path(container_path);
        let args = vec![
            "-k".into(),
            keys_path.to_string_lossy().into_owned(),
            "-t".into(),
            if is_xci { "xci".into() } else { "pfs".into() },
            "--fstree".into(),
            container_path.to_string_lossy().into_owned(),
        ];
        self.run(&args, cancel, |_| {}).await
    }

    /// Extract a single virtual file from an `.nsp` or `.xci` (very fast for metadata/CNMT inspection).
    pub async fn extract_single_virtual_file(
        &self,
        container_path: &Path,
        virtual_path: &str,
        out_path: &Path,
        keys_path: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let is_xci = is_xci_path(container_path);
        let args = vec![
            "-k".into(),
            keys_path.to_string_lossy().into_owned(),
            "-t".into(),
            if is_xci { "xci".into() } else { "pfs".into() },
            "-x".into(),
            virtual_path.to_owned(),
            out_path.to_string_lossy().into_owned(),
            container_path.to_string_lossy().into_owned(),
        ];
        self.run(&args, cancel, |_| {}).await.map(|_| ())
    }

    /// Extract all contents of an `.nsp` (PFS0) or the `secure` partition of an `.xci`.
    pub async fn extract_container<F>(
        &self,
        container_path: &Path,
        out_dir: &Path,
        keys_path: &Path,
        cancel: &AtomicBool,
        on_log: F,
    ) -> Result<(), String>
    where
        F: FnMut(String),
    {
        std::fs::create_dir_all(out_dir)
            .map_err(|e| format!("No se pudo crear directorio temporal: {e}"))?;

        let is_xci = is_xci_path(container_path);
        let args = if is_xci {
            vec![
                "-k".into(),
                keys_path.to_string_lossy().into_owned(),
                "-t".into(),
                "xci".into(),
                "--secure".into(),
                out_dir.to_string_lossy().into_owned(),
                container_path.to_string_lossy().into_owned(),
            ]
        } else {
            vec![
                "-k".into(),
                keys_path.to_string_lossy().into_owned(),
                "-t".into(),
                "pfs".into(),
                "-x".into(),
                out_dir.to_string_lossy().into_owned(),
                container_path.to_string_lossy().into_owned(),
            ]
        };

        self.run(&args, cancel, on_log).await.map(|_| ())
    }

    /// Inspect an `.nca` header to determine content type, Program ID, Rights ID, and partitions.
    pub async fn inspect_nca(
        &self,
        nca_path: &Path,
        keys_path: &Path,
        tik_path: Option<&Path>,
        titlekey_hex: Option<&str>,
        cancel: &AtomicBool,
    ) -> Result<NcaInfo, String> {
        let mut args = vec![
            "-k".into(),
            keys_path.to_string_lossy().into_owned(),
            "-t".into(),
            "nca".into(),
        ];
        if let Some(tk) = titlekey_hex {
            args.push("--titlekey".into());
            args.push(tk.to_owned());
        } else if let Some(tik) = tik_path {
            args.push("--tik".into());
            args.push(tik.to_string_lossy().into_owned());
        }
        args.push(nca_path.to_string_lossy().into_owned());

        let out = self.run(&args, cancel, |_| {}).await?;
        Ok(parse_nca_stdout(&out))
    }

    /// Extract partitions from an `.nca` (with optional `--basenca`, `--tik` or `--titlekey`).
    #[allow(clippy::too_many_arguments)]
    pub async fn extract_nca<F>(
        &self,
        nca_path: &Path,
        keys_path: &Path,
        tik_path: Option<&Path>,
        titlekey_hex: Option<&str>,
        base_nca: Option<&Path>,
        part0_dir: Option<&Path>,
        part1_dir: Option<&Path>,
        cancel: &AtomicBool,
        mut on_log: F,
    ) -> Result<(), String>
    where
        F: FnMut(String),
    {
        let build_args = |use_titlekey: bool| -> Vec<String> {
            let mut args = vec![
                "-k".into(),
                keys_path.to_string_lossy().into_owned(),
                "-t".into(),
                "nca".into(),
            ];
            if use_titlekey {
                if let Some(tk) = titlekey_hex {
                    args.push("--titlekey".into());
                    args.push(tk.to_owned());
                }
            } else if let Some(tik) = tik_path {
                args.push("--tik".into());
                args.push(tik.to_string_lossy().into_owned());
            } else if let Some(tk) = titlekey_hex {
                args.push("--titlekey".into());
                args.push(tk.to_owned());
            }
            if let Some(base) = base_nca {
                args.push("--basenca".into());
                args.push(base.to_string_lossy().into_owned());
            }
            if let Some(p0) = part0_dir {
                args.push("-x".into());
                args.push("/0".into());
                args.push(p0.to_string_lossy().into_owned());
            }
            if let Some(p1) = part1_dir {
                args.push("-x".into());
                args.push("/1".into());
                args.push(p1.to_string_lossy().into_owned());
            }
            args.push(nca_path.to_string_lossy().into_owned());
            args
        };

        // Prefer --tik first, fall back to raw --titlekey if a scene ticket fails validation
        let first_args = build_args(false);
        match self.run(&first_args, cancel, &mut on_log).await {
            Ok(_) => Ok(()),
            Err(first_err) => {
                if tik_path.is_some() && titlekey_hex.is_some() && !cancel.load(Ordering::Relaxed) {
                    on_log("Ticket estándar falló, reintentando con --titlekey directo...".into());
                    let fallback_args = build_args(true);
                    self.run(&fallback_args, cancel, on_log)
                        .await
                        .map(|_| ())
                        .map_err(|e| format!("{first_err}\nFallback --titlekey falló: {e}"))
                } else {
                    Err(first_err)
                }
            }
        }
    }
}

pub fn is_xci_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.eq_ignore_ascii_case("xci"))
        .unwrap_or(false)
}

fn current_target_triple() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "x86_64-unknown-linux-gnu"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "aarch64-unknown-linux-gnu"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "aarch64-apple-darwin"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "x86_64-apple-darwin"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "x86_64-pc-windows-msvc"
    }
}

/// Parse `nstool -t nca` stdout into structured fields.
pub fn parse_nca_stdout(stdout: &str) -> NcaInfo {
    let mut info = NcaInfo::default();
    let mut current_part: Option<usize> = None;

    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("Content Type:") {
            info.content_type = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("Program Id:") {
            let clean = rest.trim().trim_start_matches("0x").trim_start_matches("0X");
            if let Ok(tid) = u64::from_str_radix(clean, 16) {
                info.program_id = Some(tid);
            }
        } else if let Some(rest) = line.strip_prefix("Rights Id:") {
            let rid = rest.trim().to_ascii_lowercase();
            if !rid.is_empty() && !rid.chars().all(|c| c == '0') {
                info.rights_id = Some(rid);
            }
        } else if line.starts_with("Partition 0") {
            current_part = Some(0);
        } else if line.starts_with("Partition 1") {
            current_part = Some(1);
        } else if line.starts_with("Partition ") {
            current_part = None;
        } else if let Some(rest) = line.strip_prefix("Format Type:") {
            let fmt = rest.trim().to_owned();
            match current_part {
                Some(0) => info.part0_format = Some(fmt),
                Some(1) => info.part1_format = Some(fmt),
                _ => {}
            }
        }
    }

    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_nca_stdout_extracts_fields() {
        let sample = r#"
[NCA Header]
  Format Type:     NCA3
  Content Type:    Program
  Program Id:      0x0100123456780000
  Rights Id:       01001234567800000000000000000001
  Partitions:
    Partition 0:
      Format Type:   PFS0 (ExeFs)
    Partition 1:
      Format Type:   RomFs
"#;
        let info = parse_nca_stdout(sample);
        assert_eq!(info.content_type.as_deref(), Some("Program"));
        assert_eq!(info.program_id, Some(0x0100_1234_5678_0000));
        assert_eq!(
            info.rights_id.as_deref(),
            Some("01001234567800000000000000000001")
        );
        assert_eq!(info.part0_format.as_deref(), Some("PFS0 (ExeFs)"));
        assert_eq!(info.part1_format.as_deref(), Some("RomFs"));
    }
}
