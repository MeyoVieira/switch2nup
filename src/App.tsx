import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { useAutoAnimate } from "@formkit/auto-animate/react";
import NumberFlow from "@number-flow/react";
import { AnimatePresence, motion } from "motion/react";
import { toast } from "sonner";
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  Disc3,
  FileCheck2,
  FolderOpen,
  Gamepad2,
  KeyRound,
  Layers,
  PackagePlus,
  Plus,
  RefreshCw,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  Upload,
  XCircle,
} from "lucide-react";

import { PipelineStepper } from "./components/PipelineStepper";
import { SpotlightCard } from "./components/SpotlightCard";
import { RingSpinner } from "./components/SvgSpinners";
import {
  UpdateBanner,
  type AvailableUpdateInfo,
} from "./components/UpdateBanner";
import { VerifyModal, type VerifyModalState } from "./components/VerifyModal";
import type {
  AppBootstrapState,
  AppSettings,
  CompressionMode,
  ConversionProgressEvent,
  ConversionResult,
  InspectedSwitchFile,
  NupVerifyReport,
} from "./types";
import { formatBytes, suggestOutputPath } from "./utils";

const COMPRESSION_OPTIONS: { id: CompressionMode; label: string; hint: string }[] = [
  { id: "balanced", label: "Zstd 3", hint: "Balanceada" },
  { id: "fast", label: "Rápida", hint: "Zstd 1" },
  { id: "raw", label: "Raw", hint: "Sin compresión" },
];

export function App() {
  const [bootstrap, setBootstrap] = useState<AppBootstrapState | null>(null);
  const [settings, setSettings] = useState<AppSettings>({
    keys_path: null,
    output_dir: null,
    temp_dir: null,
    compression_mode: "balanced",
    verify_after_pack: true,
  });
  const [keysValid, setKeysValid] = useState(false);
  const [keysMessage, setKeysMessage] = useState<string | null>(null);

  const [baseFile, setBaseFile] = useState<InspectedSwitchFile | null>(null);
  const [updateFiles, setUpdateFiles] = useState<InspectedSwitchFile[]>([]);
  const [dlcFiles, setDlcFiles] = useState<InspectedSwitchFile[]>([]);
  const [outputPath, setOutputPath] = useState<string>("");

  const [isDragging, setIsDragging] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [isConverting, setIsConverting] = useState(false);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [showLogs, setShowLogs] = useState(false);

  const [progress, setProgress] = useState<ConversionProgressEvent | null>(null);
  const [logs, setLogs] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [result, setResult] = useState<ConversionResult | null>(null);
  const [verifyModal, setVerifyModal] = useState<VerifyModalState | null>(null);

  const [pendingUpdate, setPendingUpdate] = useState<Update | null>(null);
  const [updateInfo, setUpdateInfo] = useState<AvailableUpdateInfo | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [installingUpdate, setInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<number | null>(null);

  const [updatesListRef] = useAutoAnimate({ duration: 200 });
  const [dlcsListRef] = useAutoAnimate({ duration: 200 });
  const logEndRef = useRef<HTMLDivElement>(null);

  const persistSettings = useCallback(async (next: AppSettings) => {
    setSettings(next);
    try {
      await invoke("save_settings", { settings: next });
    } catch {
      // Non-fatal in browser preview
    }
  }, []);

  // Load initial settings, auto-detected prod.keys, and nstool status
  useEffect(() => {
    invoke<AppBootstrapState>("get_bootstrap_state")
      .then((state) => {
        setBootstrap(state);
        setSettings(state.settings);
        setKeysValid(state.keys_valid);
      })
      .catch((err) => {
        setError(`Error inicializando backend: ${String(err)}`);
      });
  }, []);

  const checkForAppUpdates = useCallback(async (silent: boolean) => {
    setCheckingUpdate(true);
    try {
      const update = await check();
      if (update) {
        setPendingUpdate(update);
        setUpdateInfo({
          version: update.version,
          currentVersion: update.currentVersion,
          notes: update.body ?? null,
        });
        if (!silent) {
          toast.success(`Nueva versión v${update.version} disponible`);
        }
      } else if (!silent) {
        toast.info("Switch2NUP ya está actualizado");
      }
    } catch (err) {
      if (!silent) {
        toast.error("No se pudo comprobar actualizaciones", {
          description: String(err),
        });
      }
    } finally {
      setCheckingUpdate(false);
    }
  }, []);

  // Silent update check 2s after app launch
  useEffect(() => {
    const timer = window.setTimeout(() => {
      void checkForAppUpdates(true);
    }, 2000);
    return () => window.clearTimeout(timer);
  }, [checkForAppUpdates]);

  const handleInstallUpdate = async () => {
    if (!pendingUpdate || installingUpdate) return;
    setInstallingUpdate(true);
    setUpdateProgress(0);
    let totalBytes = 0;
    let downloadedBytes = 0;

    try {
      await pendingUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          totalBytes = event.data.contentLength ?? 0;
        } else if (event.event === "Progress") {
          downloadedBytes += event.data.chunkLength;
          if (totalBytes > 0) {
            setUpdateProgress(Math.min(99, (downloadedBytes / totalBytes) * 100));
          }
        } else if (event.event === "Finished") {
          setUpdateProgress(100);
        }
      });
      toast.success("Actualización instalada", {
        description: "Reiniciando Switch2NUP...",
      });
      await relaunch();
    } catch (err) {
      toast.error("No se pudo instalar la actualización", {
        description: String(err),
      });
      setInstallingUpdate(false);
      setUpdateProgress(null);
    }
  };

  // Listen to conversion progress and logs from Rust backend
  useEffect(() => {
    const unlistenProgress = listen<ConversionProgressEvent>(
      "conversion-progress",
      (event) => {
        setProgress(event.payload);
      },
    );
    const unlistenLog = listen<string>("conversion-log", (event) => {
      setLogs((prev) => [...prev.slice(-300), event.payload]);
    });

    return () => {
      unlistenProgress.then((fn) => fn());
      unlistenLog.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (showLogs) {
      logEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [logs, showLogs]);

  // Lazy-loaded milestone confetti on successful NUP build (matching editorial palette)
  const triggerCelebration = useCallback(async () => {
    try {
      const confetti = (await import("canvas-confetti")).default;
      confetti({
        particleCount: 60,
        spread: 60,
        origin: { y: 0.72 },
        colors: ["#141416", "#9E1B24", "#E58A8A", "#F0A841"],
        disableForReducedMotion: true,
      });
    } catch {
      // Optional visual flourish
    }
  }, []);

  // Inspect and auto-classify one or more Switch files (.nsp / .xci)
  const ingestPaths = useCallback(
    async (paths: string[], forcedSlot?: "base" | "update" | "dlc") => {
      const validPaths = paths.filter((p) => /\.(nsp|xci)$/i.test(p));
      if (validPaths.length === 0) {
        toast.warning("Formato no soportado", {
          description: "Selecciona archivos con extensión .nsp o .xci.",
        });
        return;
      }
      if (!settings.keys_path || !keysValid) {
        toast.warning("Falta prod.keys", {
          description: "Selecciona primero tu archivo prod.keys en la barra superior.",
        });
        return;
      }

      setError(null);
      setResult(null);
      setIsInspecting(true);

      try {
        for (const p of validPaths) {
          const info = await invoke<InspectedSwitchFile>("inspect_file", {
            filePath: p,
            keysPath: settings.keys_path,
          });

          const target =
            forcedSlot ??
            (info.kind === "update"
              ? "update"
              : info.kind === "addon" || info.kind === "addon_update"
                ? "dlc"
                : "base");

          if (target === "base") {
            setBaseFile(info);
            setOutputPath((prev) =>
              prev ? prev : suggestOutputPath(info, settings.output_dir),
            );
            toast.success("Juego Base cargado", {
              description: info.title_name ?? info.file_name,
            });
          } else if (target === "update") {
            setUpdateFiles((prev) =>
              prev.some((f) => f.path === info.path) ? prev : [...prev, info],
            );
            toast.success("Update añadido", {
              description: `${info.display_version ? `v${info.display_version}` : info.version_display} · ${info.file_name}`,
            });
          } else {
            setDlcFiles((prev) =>
              prev.some((f) => f.path === info.path) ? prev : [...prev, info],
            );
            toast.success("DLC añadido", {
              description: `${info.title_id.toUpperCase()} · ${info.file_name}`,
            });
          }
        }
      } catch (err) {
        const msg = String(err);
        setError(msg);
        toast.error("No se pudo inspeccionar el archivo", {
          description: msg,
        });
      } finally {
        setIsInspecting(false);
      }
    },
    [settings.keys_path, settings.output_dir, keysValid],
  );

  // Native Tauri v2 drag & drop listener
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "over") {
          setIsDragging(true);
        } else if (event.payload.type === "drop") {
          setIsDragging(false);
          if (!isConverting) {
            ingestPaths(event.payload.paths);
          }
        } else {
          setIsDragging(false);
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {
        // Ignore outside Tauri webview
      });

    return () => {
      unlisten?.();
    };
  }, [ingestPaths, isConverting]);

  const handleSelectKeys = async () => {
    const selected = await open({
      title: "Seleccionar prod.keys",
      multiple: false,
      filters: [{ name: "Switch Keys", extensions: ["keys", "txt"] }],
    });
    if (typeof selected !== "string") return;

    try {
      const count = await invoke<number>("validate_keys_file", { path: selected });
      setKeysValid(true);
      setKeysMessage(`${count} claves`);
      setError(null);
      await persistSettings({ ...settings, keys_path: selected });
      toast.success("prod.keys validado", {
        description: `${count} claves cargadas correctamente.`,
      });
    } catch (err) {
      const msg = String(err);
      setKeysValid(false);
      setKeysMessage(null);
      setError(msg);
      toast.error("Archivo prod.keys inválido", { description: msg });
    }
  };

  const handlePickFiles = async (slot?: "base" | "update" | "dlc") => {
    const multiple = slot !== "base";
    const selected = await open({
      title:
        slot === "base"
          ? "Seleccionar Juego Base (.nsp / .xci)"
          : slot === "update"
            ? "Seleccionar Update(s) (.nsp / .xci)"
            : slot === "dlc"
              ? "Seleccionar DLC(s) (.nsp / .xci)"
              : "Seleccionar archivos Switch (.nsp / .xci)",
      multiple,
      filters: [{ name: "Nintendo Switch ROMs", extensions: ["nsp", "xci"] }],
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];
    await ingestPaths(paths, slot);
  };

  const handlePickOutput = async () => {
    const defaultPath =
      outputPath ||
      (baseFile ? suggestOutputPath(baseFile, settings.output_dir) : "game.nup");
    const chosen = await save({
      title: "Guardar archivo .nup como",
      defaultPath,
      filters: [{ name: "NUP Package", extensions: ["nup"] }],
    });
    if (chosen) {
      const normalized = chosen.toLowerCase().endsWith(".nup")
        ? chosen
        : `${chosen}.nup`;
      setOutputPath(normalized);
      const dir = normalized.replace(/[/\\][^/\\]+$/, "");
      if (dir) {
        await persistSettings({ ...settings, output_dir: dir });
      }
    }
  };

  const handlePickTempDir = async () => {
    const chosen = await open({
      title: "Seleccionar carpeta temporal",
      directory: true,
      multiple: false,
    });
    if (typeof chosen === "string") {
      await persistSettings({ ...settings, temp_dir: chosen });
      toast.info("Carpeta temporal actualizada");
    }
  };

  const handleVerifyExistingNup = async () => {
    const selected = await open({
      title: "Verificar archivo .nup",
      multiple: false,
      filters: [{ name: "NUP Package", extensions: ["nup"] }],
    });
    if (typeof selected !== "string") return;

    setVerifyModal({ path: selected, report: null, error: null, loading: true });
    try {
      const report = await invoke<NupVerifyReport>("verify_nup_file", {
        path: selected,
        deep: true,
      });
      setVerifyModal({ path: selected, report, error: null, loading: false });
      toast.success("Archivo .nup íntegro", {
        description: `${report.package_count} paquetes · ${report.file_count} archivos verificados.`,
      });
    } catch (err) {
      const msg = String(err);
      setVerifyModal({
        path: selected,
        report: null,
        error: msg,
        loading: false,
      });
      toast.error("Fallo de verificación .nup", { description: msg });
    }
  };

  const handleStartConversion = async () => {
    if (!settings.keys_path || !keysValid) {
      toast.warning("Necesitas seleccionar un archivo prod.keys válido.");
      return;
    }
    if (!baseFile) {
      toast.warning("Selecciona al menos el archivo del Juego Base.");
      return;
    }

    const finalOut =
      outputPath.trim() || suggestOutputPath(baseFile, settings.output_dir);
    setOutputPath(finalOut);

    setError(null);
    setResult(null);
    setLogs([]);
    setProgress({
      stage: "validating",
      message: "Iniciando conversión...",
      percent: 2,
      processed_files: null,
      total_files: null,
    });
    setIsConverting(true);

    try {
      const res = await invoke<ConversionResult>("start_conversion", {
        request: {
          keys_path: settings.keys_path,
          base_path: baseFile.path,
          update_paths: updateFiles.map((u) => u.path),
          dlc_paths: dlcFiles.map((d) => d.path),
          output_path: finalOut,
          temp_dir: settings.temp_dir,
          compression_mode: settings.compression_mode,
          verify_after_pack: settings.verify_after_pack,
        },
      });
      setResult(res);
      toast.success("Conversión completada", {
        description: `${res.stats.package_count} paquete(s) unidos en ${formatBytes(res.stats.final_file_size)}`,
      });
      void triggerCelebration();
    } catch (err) {
      const msg = String(err);
      setError(msg);
      if (msg.toLowerCase().includes("cancelada")) {
        toast.info("Conversión cancelada", {
          description: "Los archivos temporales fueron eliminados.",
        });
      } else {
        toast.error("Error durante la conversión", { description: msg });
      }
    } finally {
      setIsConverting(false);
    }
  };

  const handleCancel = async () => {
    await invoke("cancel_conversion");
  };

  const handleClearAll = () => {
    setBaseFile(null);
    setUpdateFiles([]);
    setDlcFiles([]);
    setOutputPath("");
    setResult(null);
    setError(null);
    setProgress(null);
    setLogs([]);
  };

  const mismatchedExtras = useMemo(
    () =>
      baseFile
        ? [...updateFiles, ...dlcFiles].filter(
            (f) => f.base_title_id !== baseFile.base_title_id,
          )
        : [],
    [baseFile, updateFiles, dlcFiles],
  );

  const sizeBreakdown = useMemo(() => {
    const baseBytes = baseFile?.file_size ?? 0;
    const updBytes = updateFiles.reduce((acc, u) => acc + u.file_size, 0);
    const dlcBytes = dlcFiles.reduce((acc, d) => acc + d.file_size, 0);
    const total = baseBytes + updBytes + dlcBytes;
    return {
      baseBytes,
      updBytes,
      dlcBytes,
      total,
      basePct: total > 0 ? Math.max(8, (baseBytes / total) * 100) : 0,
      updPct: total > 0 && updBytes > 0 ? Math.max(6, (updBytes / total) * 100) : 0,
      dlcPct: total > 0 && dlcBytes > 0 ? Math.max(6, (dlcBytes / total) * 100) : 0,
    };
  }, [baseFile, updateFiles, dlcFiles]);

  const totalPackagesSelected =
    (baseFile ? 1 : 0) + updateFiles.length + dlcFiles.length;

  const savedPercent = useMemo(() => {
    if (!result || result.stats.uncompressed_bytes === 0) return 0;
    const saved =
      100 - (result.stats.final_file_size / result.stats.uncompressed_bytes) * 100;
    return Math.max(0, Math.round(saved));
  }, [result]);

  const canConvert =
    !isConverting &&
    !isInspecting &&
    keysValid &&
    Boolean(baseFile) &&
    Boolean(bootstrap?.nstool_available);

  return (
    <div className="min-h-screen bg-[#F4F4F3] text-[#141416] flex flex-col">
      {/* Crisp Editorial Top Header */}
      <motion.header
        initial={{ opacity: 0, y: -8 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
        className="px-6 pt-5 pb-3 max-w-5xl w-full mx-auto flex items-center justify-between gap-4"
      >
        <div className="flex items-center gap-3.5">
          <div className="w-11 h-11 rounded-2xl bg-[#141416] text-white flex items-center justify-center shadow-sm">
            <Gamepad2 className="w-5 h-5" />
          </div>
          <div>
            <p className="text-[11px] font-medium text-[#8A8A8E] leading-none mb-1">
              Nintendo Switch → .NUP v1
            </p>
            <h1 className="text-xl font-bold tracking-tight text-[#141416] leading-none">
              Switch2NUP
            </h1>
          </div>
        </div>

        <div className="flex items-center gap-2.5 flex-wrap justify-end">
          {/* prod.keys clean pill button */}
          <motion.button
            whileTap={{ scale: 0.97 }}
            onClick={handleSelectKeys}
            disabled={isConverting}
            className="relative inline-flex items-center gap-2 px-3.5 py-2 rounded-full text-xs font-semibold bg-white border border-black/[0.06] text-[#141416] shadow-[0_2px_8px_rgba(0,0,0,0.04)] hover:bg-[#FAFAFA] transition cursor-pointer disabled:opacity-50"
            title={settings.keys_path ?? "Seleccionar prod.keys"}
          >
            <span
              className={`w-2 h-2 rounded-full ${
                keysValid ? "bg-[#141416]" : "bg-[#9E1B24] animate-pulse"
              }`}
            />
            <KeyRound className="w-3.5 h-3.5 text-[#6E6E73]" />
            <span>
              {keysValid
                ? keysMessage
                  ? `prod.keys · ${keysMessage}`
                  : "prod.keys listo"
                : "Cargar prod.keys"}
            </span>
          </motion.button>

          {/* Verify existing .nup */}
          <motion.button
            whileTap={{ scale: 0.97 }}
            onClick={handleVerifyExistingNup}
            disabled={isConverting}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-full text-xs font-semibold bg-white border border-black/[0.06] text-[#141416] shadow-[0_2px_8px_rgba(0,0,0,0.04)] hover:bg-[#FAFAFA] transition cursor-pointer disabled:opacity-50"
          >
            <ShieldCheck className="w-3.5 h-3.5 text-[#9E1B24]" />
            Verificar .nup
          </motion.button>

          {/* Check for updates button */}
          <motion.button
            whileTap={{ scale: 0.94 }}
            onClick={() => checkForAppUpdates(false)}
            disabled={isConverting || checkingUpdate || installingUpdate}
            title="Buscar actualizaciones"
            className="w-9 h-9 rounded-full bg-white border border-black/[0.06] text-[#6E6E73] hover:text-[#141416] hover:bg-[#FAFAFA] shadow-[0_2px_8px_rgba(0,0,0,0.04)] flex items-center justify-center transition cursor-pointer disabled:opacity-50"
          >
            <RefreshCw
              className={`w-3.5 h-3.5 ${checkingUpdate ? "animate-spin text-[#9E1B24]" : ""}`}
            />
          </motion.button>

          {/* Signature Crimson Circular + Button */}
          <motion.button
            whileHover={{ scale: 1.05 }}
            whileTap={{ scale: 0.94 }}
            onClick={() => !isConverting && handlePickFiles()}
            disabled={isConverting || isInspecting}
            title="Añadir archivos .nsp o .xci"
            className="w-9 h-9 rounded-full bg-[#9E1B24] hover:bg-[#8A161E] text-white flex items-center justify-center shadow-[0_6px_16px_-6px_rgba(158,27,36,0.7)] transition cursor-pointer disabled:opacity-40"
          >
            <Plus className="w-4 h-4 stroke-[2.5]" />
          </motion.button>
        </div>
      </motion.header>

      {/* Main Bento Workspace */}
      <main className="flex-1 max-w-5xl w-full mx-auto px-6 py-3 space-y-4">
        {/* Auto-Update Available Banner */}
        <UpdateBanner
          update={updateInfo}
          installing={installingUpdate}
          downloadPercent={updateProgress}
          onInstall={handleInstallUpdate}
          onDismiss={() => setUpdateInfo(null)}
        />

        {/* Missing nstool warning */}
        <AnimatePresence>
          {bootstrap && !bootstrap.nstool_available && (
            <motion.div
              initial={{ opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              className="rounded-2xl border border-[#9E1B24]/25 bg-[#FDF2F2] px-4 py-3 flex items-start gap-3 text-xs text-[#9E1B24]"
            >
              <XCircle className="w-4 h-4 shrink-0 mt-0.5" />
              <div>
                <p className="font-bold">Motor nstool no disponible</p>
                <p className="text-[#9E1B24]/80 mt-0.5">{bootstrap.nstool_error}</p>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* TOP BENTO ROW: Obsidian Hero Summary + Crimson Hatched Dropzone */}
        <div className="grid grid-cols-1 md:grid-cols-12 gap-4">
          {/* Obsidian Hero Card */}
          <motion.section
            initial={{ opacity: 0, y: 12 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }}
            className="md:col-span-7 rounded-[26px] bento-dark text-white p-5 flex flex-col justify-between gap-5"
          >
            <div className="flex items-center justify-between gap-3 flex-wrap">
              <div>
                <p className="text-xs text-white/55 font-medium">
                  Paquete unificado · Base + Update + DLC
                </p>
              </div>

              {/* Pill Segmented Control inside Dark Hero (matches 30d/90d pill toggle!) */}
              <div className="inline-flex items-center p-1 rounded-full bg-white/[0.08] border border-white/[0.08]">
                {COMPRESSION_OPTIONS.map((opt) => {
                  const selected = settings.compression_mode === opt.id;
                  return (
                    <button
                      key={opt.id}
                      disabled={isConverting}
                      onClick={() =>
                        persistSettings({ ...settings, compression_mode: opt.id })
                      }
                      title={opt.hint}
                      className={`relative px-3 py-1 rounded-full text-[11px] font-semibold transition-colors cursor-pointer ${
                        selected ? "text-[#141416]" : "text-white/65 hover:text-white"
                      }`}
                    >
                      {selected && (
                        <motion.span
                          layoutId="compression-active-pill"
                          transition={{
                            type: "spring",
                            stiffness: 480,
                            damping: 34,
                          }}
                          className="absolute inset-0 rounded-full bg-white shadow-sm"
                        />
                      )}
                      <span className="relative z-10">{opt.label}</span>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Big Bold Tabular Metric Row */}
            <div className="flex items-end justify-between gap-4 flex-wrap">
              <div>
                <div className="text-3xl sm:text-4xl font-bold tracking-tight tabular-nums leading-none">
                  {formatBytes(sizeBreakdown.total)}
                </div>
                <p className="text-xs text-white/50 mt-2 truncate max-w-[320px]">
                  {baseFile
                    ? baseFile.title_name ?? baseFile.file_name
                    : "Arrastra o añade archivos .nsp / .xci para empezar"}
                </p>
              </div>

              <div className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-full bg-white text-[#141416] text-xs font-bold tabular-nums shadow-sm">
                <NumberFlow value={totalPackagesSelected} />
                <span>
                  {totalPackagesSelected === 1 ? "paquete" : "paquetes"}
                </span>
              </div>
            </div>

            {/* Segmented Proportion Bar + Editorial Legend Dots */}
            <div className="space-y-2.5">
              <div className="w-full h-2 rounded-full bg-white/10 overflow-hidden flex gap-0.5">
                {sizeBreakdown.basePct > 0 && (
                  <motion.div
                    initial={{ width: 0 }}
                    animate={{ width: `${sizeBreakdown.basePct}%` }}
                    transition={{ type: "spring", stiffness: 200, damping: 28 }}
                    className="h-full rounded-full bg-white"
                  />
                )}
                {sizeBreakdown.updPct > 0 && (
                  <motion.div
                    initial={{ width: 0 }}
                    animate={{ width: `${sizeBreakdown.updPct}%` }}
                    transition={{ type: "spring", stiffness: 200, damping: 28 }}
                    className="h-full rounded-full bg-[#D94A54]"
                  />
                )}
                {sizeBreakdown.dlcPct > 0 && (
                  <motion.div
                    initial={{ width: 0 }}
                    animate={{ width: `${sizeBreakdown.dlcPct}%` }}
                    transition={{ type: "spring", stiffness: 200, damping: 28 }}
                    className="h-full rounded-full bg-[#F0A841]"
                  />
                )}
              </div>

              <div className="flex items-center justify-between text-[11px] text-white/55 tabular-nums">
                <div className="flex items-center gap-4">
                  <span className="inline-flex items-center gap-1.5">
                    <span className="w-2 h-2 rounded-full bg-white" />
                    Base ({baseFile ? 1 : 0})
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <span className="w-2 h-2 rounded-full bg-[#D94A54]" />
                    Updates ({updateFiles.length})
                  </span>
                  <span className="inline-flex items-center gap-1.5">
                    <span className="w-2 h-2 rounded-full bg-[#F0A841]" />
                    DLC ({dlcFiles.length})
                  </span>
                </div>
                <span className="font-mono text-white/40">Zstd MT</span>
              </div>
            </div>
          </motion.section>

          {/* Crimson Diagonal-Hatch Dropzone Card */}
          <motion.div
            initial={{ opacity: 0, y: 12 }}
            animate={{
              opacity: 1,
              y: 0,
              scale: isDragging ? 1.015 : 1,
            }}
            transition={{ duration: 0.3, delay: 0.05, ease: [0.22, 1, 0.36, 1] }}
            onClick={() => !isConverting && handlePickFiles()}
            className={`md:col-span-5 rounded-[26px] crimson-hatch text-white p-5 flex flex-col justify-between cursor-pointer transition-all ${
              isDragging ? "ring-4 ring-[#9E1B24]/30" : ""
            } ${isConverting ? "opacity-60 pointer-events-none" : ""}`}
          >
            <div className="flex items-center justify-between">
              <span className="text-xs font-medium text-white/80">
                Zona rápida de carga
              </span>
              <motion.div
                animate={isDragging ? { y: [0, -4, 0] } : { y: 0 }}
                transition={
                  isDragging
                    ? { duration: 0.85, repeat: Infinity, ease: "easeInOut" }
                    : { duration: 0.2 }
                }
                className="w-9 h-9 rounded-xl bg-white/15 backdrop-blur-sm flex items-center justify-center"
              >
                {isInspecting ? (
                  <RingSpinner className="w-4 h-4 text-white" />
                ) : (
                  <Upload className="w-4 h-4 text-white" />
                )}
              </motion.div>
            </div>

            <div className="my-3">
              <p className="text-2xl font-bold tracking-tight leading-snug">
                {isInspecting
                  ? "Analizando..."
                  : isDragging
                    ? "Suelta aquí"
                    : "Arrastra .nsp / .xci"}
              </p>
              <p className="text-xs text-white/75 mt-1">
                Auto-clasifica Base, Updates (BKTR) y DLCs al soltarlos juntos.
              </p>
            </div>

            <div className="flex items-center justify-between pt-2 border-t border-white/15 text-[11px] font-medium text-white/85">
              <span>Clic para explorar archivos</span>
              <span className="px-2 py-0.5 rounded-full bg-white/15 font-mono">
                NSP · XCI
              </span>
            </div>
          </motion.div>
        </div>

        {/* MIDDLE BENTO GRID — 3 Crisp White Category Cards (Obsidian / Crimson / Coral) */}
        <div className="grid grid-cols-1 lg:grid-cols-3 gap-4">
          {/* CARD 1: JUEGO BASE (Obsidian Accent) */}
          <SpotlightCard delay={0.07} className="p-5">
            <div>
              <div className="flex items-start justify-between mb-4">
                <div className="w-11 h-11 rounded-2xl bg-[#141416] text-white flex items-center justify-center shadow-sm">
                  <Disc3 className="w-5 h-5" />
                </div>
                <div className="flex items-center gap-1.5">
                  <span className="text-[11px] font-semibold px-2.5 py-1 rounded-full bg-[#F4F4F3] text-[#141416]">
                    Requerido
                  </span>
                  {baseFile && !isConverting && (
                    <motion.button
                      whileTap={{ scale: 0.9 }}
                      onClick={() => setBaseFile(null)}
                      className="w-7 h-7 rounded-full bg-[#F4F4F3] text-[#8A8A8E] hover:text-[#9E1B24] hover:bg-[#FDF2F2] flex items-center justify-center transition cursor-pointer"
                      title="Quitar juego base"
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                    </motion.button>
                  )}
                </div>
              </div>

              <div className="flex items-baseline justify-between">
                <h2 className="text-sm font-semibold text-[#8A8A8E]">Juego Base</h2>
                <span className="text-xs font-mono text-[#8A8A8E]">
                  {baseFile ? baseFile.container_format : "0 / 1"}
                </span>
              </div>

              <div className="mt-1 mb-3">
                <p className="text-xl font-bold tracking-tight text-[#141416] truncate">
                  {baseFile ? baseFile.title_name ?? baseFile.file_name : "Sin seleccionar"}
                </p>
                <div className="w-full h-1.5 rounded-full bg-[#EFEFEE] mt-2.5 overflow-hidden">
                  <motion.div
                    className="h-full rounded-full bg-[#141416]"
                    initial={false}
                    animate={{ width: baseFile ? "100%" : "0%" }}
                    transition={{ type: "spring", stiffness: 220, damping: 28 }}
                  />
                </div>
              </div>

              <AnimatePresence mode="wait">
                {baseFile ? (
                  <motion.div
                    key={baseFile.path}
                    initial={{ opacity: 0, y: 4 }}
                    animate={{ opacity: 1, y: 0 }}
                    exit={{ opacity: 0, y: -4 }}
                    className="rounded-2xl bg-[#F4F4F3] px-3.5 py-2.5 space-y-1"
                  >
                    <p
                      className="text-[11px] font-medium text-[#141416] truncate"
                      title={baseFile.file_name}
                    >
                      {baseFile.file_name}
                    </p>
                    <div className="flex items-center justify-between text-[11px] text-[#8A8A8E] tabular-nums">
                      <span className="font-mono">{baseFile.title_id.toUpperCase()}</span>
                      <span className="font-semibold text-[#141416]">
                        {formatBytes(baseFile.file_size)}
                      </span>
                    </div>
                  </motion.div>
                ) : (
                  <motion.p
                    key="empty-base"
                    initial={{ opacity: 0 }}
                    animate={{ opacity: 1 }}
                    className="text-xs text-[#8A8A8E] py-2"
                  >
                    Selecciona el archivo principal `.nsp` o `.xci` del juego.
                  </motion.p>
                )}
              </AnimatePresence>
            </div>

            <motion.button
              whileTap={{ scale: 0.98 }}
              onClick={() => handlePickFiles("base")}
              disabled={isConverting || isInspecting}
              className="mt-4 w-full inline-flex items-center justify-center gap-1.5 py-2.5 px-4 rounded-full text-xs font-semibold bg-[#F4F4F3] hover:bg-[#E9E9E7] text-[#141416] transition cursor-pointer disabled:opacity-50"
            >
              <FolderOpen className="w-3.5 h-3.5" />
              {baseFile ? "Cambiar Base" : "Elegir .nsp / .xci"}
            </motion.button>
          </SpotlightCard>

          {/* CARD 2: UPDATES (Crimson Accent) */}
          <SpotlightCard delay={0.12} className="p-5">
            <div>
              <div className="flex items-start justify-between mb-4">
                <div className="w-11 h-11 rounded-2xl bg-[#9E1B24] text-white flex items-center justify-center shadow-sm">
                  <Sparkles className="w-5 h-5" />
                </div>
                {updateFiles.length > 0 && !isConverting ? (
                  <button
                    onClick={() => setUpdateFiles([])}
                    className="text-[11px] font-semibold px-2.5 py-1 rounded-full bg-[#FDF2F2] text-[#9E1B24] hover:bg-[#FBE4E4] transition cursor-pointer"
                  >
                    Limpiar
                  </button>
                ) : (
                  <span className="text-[11px] font-semibold px-2.5 py-1 rounded-full bg-[#F4F4F3] text-[#8A8A8E]">
                    Opcional
                  </span>
                )}
              </div>

              <div className="flex items-baseline justify-between">
                <h2 className="text-sm font-semibold text-[#8A8A8E]">Updates</h2>
                <span className="text-xs text-[#8A8A8E] tabular-nums">
                  {formatBytes(sizeBreakdown.updBytes)}
                </span>
              </div>

              <div className="mt-1 mb-3">
                <div className="text-2xl font-bold tracking-tight text-[#141416] tabular-nums flex items-baseline gap-1.5">
                  <NumberFlow value={updateFiles.length} />
                  <span className="text-xs font-medium text-[#8A8A8E]">
                    {updateFiles.length === 1 ? "parche" : "parches"}
                  </span>
                </div>
                <div className="w-full h-1.5 rounded-full bg-[#EFEFEE] mt-2 overflow-hidden">
                  <motion.div
                    className="h-full rounded-full bg-[#9E1B24]"
                    initial={false}
                    animate={{
                      width: updateFiles.length > 0 ? "100%" : "0%",
                    }}
                    transition={{ type: "spring", stiffness: 220, damping: 28 }}
                  />
                </div>
              </div>

              {updateFiles.length > 0 ? (
                <div
                  ref={updatesListRef}
                  className="space-y-2 max-h-32 overflow-y-auto pr-1"
                >
                  {updateFiles.map((u) => (
                    <div
                      key={u.path}
                      className="rounded-2xl bg-[#F4F4F3] px-3 py-2 flex items-center justify-between gap-2"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 tabular-nums">
                          <span className="text-[10px] font-bold px-2 py-0.5 rounded-full bg-[#9E1B24] text-white">
                            {u.display_version
                              ? `v${u.display_version}`
                              : u.version_display}
                          </span>
                          <span className="text-[11px] text-[#8A8A8E]">
                            {formatBytes(u.file_size)}
                          </span>
                        </div>
                        <p
                          className="text-[11px] font-medium text-[#141416] truncate mt-0.5"
                          title={u.file_name}
                        >
                          {u.file_name}
                        </p>
                      </div>
                      {!isConverting && (
                        <button
                          onClick={() =>
                            setUpdateFiles((prev) =>
                              prev.filter((x) => x.path !== u.path),
                            )
                          }
                          className="p-1 rounded-full text-[#8A8A8E] hover:text-[#9E1B24] hover:bg-white shrink-0 transition cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              ) : (
                <p className="text-xs text-[#8A8A8E] py-2">
                  Se aplican automáticamente sobre el base (soporta BKTR).
                </p>
              )}
            </div>

            <motion.button
              whileTap={{ scale: 0.98 }}
              onClick={() => handlePickFiles("update")}
              disabled={isConverting || isInspecting}
              className="mt-4 w-full inline-flex items-center justify-center gap-1.5 py-2.5 px-4 rounded-full text-xs font-semibold bg-[#F4F4F3] hover:bg-[#E9E9E7] text-[#141416] transition cursor-pointer disabled:opacity-50"
            >
              <Plus className="w-3.5 h-3.5" />
              Añadir Update
            </motion.button>
          </SpotlightCard>

          {/* CARD 3: DLCs (Dusty Coral Accent) */}
          <SpotlightCard delay={0.17} className="p-5">
            <div>
              <div className="flex items-start justify-between mb-4">
                <div className="w-11 h-11 rounded-2xl bg-[#E58A8A] text-white flex items-center justify-center shadow-sm">
                  <PackagePlus className="w-5 h-5" />
                </div>
                {dlcFiles.length > 0 && !isConverting ? (
                  <button
                    onClick={() => setDlcFiles([])}
                    className="text-[11px] font-semibold px-2.5 py-1 rounded-full bg-[#FDF2F2] text-[#9E1B24] hover:bg-[#FBE4E4] transition cursor-pointer"
                  >
                    Limpiar
                  </button>
                ) : (
                  <span className="text-[11px] font-semibold px-2.5 py-1 rounded-full bg-[#F4F4F3] text-[#8A8A8E]">
                    Opcional
                  </span>
                )}
              </div>

              <div className="flex items-baseline justify-between">
                <h2 className="text-sm font-semibold text-[#8A8A8E]">DLCs</h2>
                <span className="text-xs text-[#8A8A8E] tabular-nums">
                  {formatBytes(sizeBreakdown.dlcBytes)}
                </span>
              </div>

              <div className="mt-1 mb-3">
                <div className="text-2xl font-bold tracking-tight text-[#141416] tabular-nums flex items-baseline gap-1.5">
                  <NumberFlow value={dlcFiles.length} />
                  <span className="text-xs font-medium text-[#8A8A8E]">
                    {dlcFiles.length === 1 ? "complemento" : "complementos"}
                  </span>
                </div>
                <div className="w-full h-1.5 rounded-full bg-[#EFEFEE] mt-2 overflow-hidden">
                  <motion.div
                    className="h-full rounded-full bg-[#E58A8A]"
                    initial={false}
                    animate={{ width: dlcFiles.length > 0 ? "100%" : "0%" }}
                    transition={{ type: "spring", stiffness: 220, damping: 28 }}
                  />
                </div>
              </div>

              {dlcFiles.length > 0 ? (
                <div
                  ref={dlcsListRef}
                  className="space-y-2 max-h-32 overflow-y-auto pr-1"
                >
                  {dlcFiles.map((d) => (
                    <div
                      key={d.path}
                      className="rounded-2xl bg-[#F4F4F3] px-3 py-2 flex items-center justify-between gap-2"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 tabular-nums">
                          <span className="text-[10px] font-mono font-bold px-2 py-0.5 rounded-full bg-[#E58A8A]/25 text-[#9E1B24]">
                            {d.title_id.toUpperCase().slice(-4)}
                          </span>
                          <span className="text-[11px] text-[#8A8A8E]">
                            {formatBytes(d.file_size)}
                          </span>
                        </div>
                        <p
                          className="text-[11px] font-medium text-[#141416] truncate mt-0.5"
                          title={d.file_name}
                        >
                          {d.file_name}
                        </p>
                      </div>
                      {!isConverting && (
                        <button
                          onClick={() =>
                            setDlcFiles((prev) =>
                              prev.filter((x) => x.path !== d.path),
                            )
                          }
                          className="p-1 rounded-full text-[#8A8A8E] hover:text-[#9E1B24] hover:bg-white shrink-0 transition cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              ) : (
                <p className="text-xs text-[#8A8A8E] py-2">
                  Añade uno o varios contenidos descargables al paquete.
                </p>
              )}
            </div>

            <motion.button
              whileTap={{ scale: 0.98 }}
              onClick={() => handlePickFiles("dlc")}
              disabled={isConverting || isInspecting}
              className="mt-4 w-full inline-flex items-center justify-center gap-1.5 py-2.5 px-4 rounded-full text-xs font-semibold bg-[#F4F4F3] hover:bg-[#E9E9E7] text-[#141416] transition cursor-pointer disabled:opacity-50"
            >
              <Plus className="w-3.5 h-3.5" />
              Añadir DLC
            </motion.button>
          </SpotlightCard>
        </div>

        {/* Title ID mismatch warning */}
        <AnimatePresence>
          {mismatchedExtras.length > 0 && (
            <motion.div
              initial={{ opacity: 0, y: -6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              className="rounded-2xl border border-[#F0A841]/40 bg-[#FEF9EE] px-4 py-3 flex items-start gap-3 text-xs text-[#8A5A10]"
            >
              <AlertTriangle className="w-4 h-4 text-[#F0A841] shrink-0 mt-0.5" />
              <div>
                <p className="font-bold">
                  Algunos Updates/DLC tienen un Title ID base distinto al juego seleccionado
                </p>
                <p className="mt-0.5 opacity-85">
                  {mismatchedExtras.map((m) => m.file_name).join(", ")}
                </p>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* BOTTOM SUMMARY & CONFIRM CARD (matches New Booking + Striped Crimson Pill CTA!) */}
        <motion.section
          initial={{ opacity: 0, y: 12 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.3, delay: 0.2, ease: [0.22, 1, 0.36, 1] }}
          className="rounded-[24px] bento-card p-5 space-y-4"
        >
          {/* Output Destination Row */}
          <div className="flex flex-col md:flex-row md:items-center gap-3">
            <div className="flex items-center gap-3 shrink-0">
              <div className="w-9 h-9 rounded-xl bg-[#F0A841]/15 text-[#C97B12] flex items-center justify-center">
                <Layers className="w-4 h-4" />
              </div>
              <div>
                <p className="text-xs font-bold text-[#141416]">Archivo de salida</p>
                <p className="text-[11px] text-[#8A8A8E]">Destino del paquete .nup</p>
              </div>
            </div>

            <div className="flex-1 flex gap-2">
              <input
                type="text"
                value={outputPath}
                onChange={(e) => setOutputPath(e.target.value)}
                disabled={isConverting}
                placeholder="/ruta/de/salida/mi_juego.nup"
                className="flex-1 rounded-full bg-[#F4F4F3] border border-transparent px-4 py-2 text-xs text-[#141416] placeholder:text-[#9A9AA0] focus:outline-none focus:bg-white focus:border-[#141416]/25 transition"
              />
              <motion.button
                whileTap={{ scale: 0.97 }}
                onClick={handlePickOutput}
                disabled={isConverting}
                className="px-4 py-2 rounded-full bg-[#141416] hover:bg-[#2A2A2E] text-xs font-semibold text-white transition cursor-pointer disabled:opacity-50 shrink-0"
              >
                Elegir...
              </motion.button>
            </div>
          </div>

          {/* Options Strip */}
          <div className="flex flex-wrap items-center justify-between gap-3 pt-3 border-t border-[#EFEFEE]">
            <label className="inline-flex items-center gap-2 text-xs font-medium text-[#141416] cursor-pointer">
              <input
                type="checkbox"
                checked={settings.verify_after_pack}
                disabled={isConverting}
                onChange={(e) =>
                  persistSettings({
                    ...settings,
                    verify_after_pack: e.target.checked,
                  })
                }
                className="rounded border-[#D4D4D8] accent-[#9E1B24] w-4 h-4"
              />
              Verificar integridad SHA-256 al finalizar
            </label>

            <button
              onClick={() => setShowAdvanced((v) => !v)}
              className="inline-flex items-center gap-1.5 text-xs font-semibold text-[#8A8A8E] hover:text-[#141416] transition cursor-pointer"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              Carpeta temporal
              <motion.span
                animate={{ rotate: showAdvanced ? 180 : 0 }}
                transition={{ duration: 0.2 }}
                className="inline-flex"
              >
                <ChevronDown className="w-3.5 h-3.5" />
              </motion.span>
            </button>
          </div>

          <AnimatePresence initial={false}>
            {showAdvanced && (
              <motion.div
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
                className="overflow-hidden"
              >
                <div className="pt-1 flex flex-col sm:flex-row sm:items-center gap-2 text-xs">
                  <input
                    type="text"
                    value={settings.temp_dir ?? ""}
                    onChange={(e) =>
                      persistSettings({
                        ...settings,
                        temp_dir: e.target.value || null,
                      })
                    }
                    disabled={isConverting}
                    placeholder="Automática (junto al archivo .nup de salida)"
                    className="flex-1 rounded-full bg-[#F4F4F3] px-4 py-2 text-xs text-[#141416] placeholder:text-[#9A9AA0]"
                  />
                  <motion.button
                    whileTap={{ scale: 0.97 }}
                    onClick={handlePickTempDir}
                    disabled={isConverting}
                    className="px-4 py-2 rounded-full bg-[#F4F4F3] hover:bg-[#E7E7E5] text-[#141416] font-semibold cursor-pointer"
                  >
                    Elegir carpeta
                  </motion.button>
                </div>
              </motion.div>
            )}
          </AnimatePresence>

          {/* Primary Striped Crimson Pill CTA + Clean Reset */}
          <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
            <motion.button
              whileTap={{ scale: 0.97 }}
              onClick={handleClearAll}
              disabled={isConverting || totalPackagesSelected === 0}
              className="px-5 py-3 rounded-full text-xs font-semibold text-[#6E6E73] hover:text-[#141416] bg-[#F4F4F3] hover:bg-[#E9E9E7] transition cursor-pointer disabled:opacity-40"
            >
              Limpiar todo
            </motion.button>

            <AnimatePresence mode="wait" initial={false}>
              {isConverting ? (
                <motion.button
                  key="cancel-btn"
                  initial={{ opacity: 0, scale: 0.97 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.97 }}
                  whileTap={{ scale: 0.98 }}
                  onClick={handleCancel}
                  className="flex-1 sm:flex-initial sm:min-w-[260px] inline-flex items-center justify-center gap-2 px-7 py-3 rounded-full text-sm font-bold bg-[#141416] hover:bg-[#27272A] text-white shadow-lg transition cursor-pointer"
                >
                  <Square className="w-3.5 h-3.5 fill-current" />
                  Cancelar conversión
                </motion.button>
              ) : (
                <motion.button
                  key="convert-btn"
                  initial={{ opacity: 0, scale: 0.97 }}
                  animate={{ opacity: 1, scale: 1 }}
                  exit={{ opacity: 0, scale: 0.97 }}
                  whileHover={canConvert ? { y: -1 } : undefined}
                  whileTap={canConvert ? { scale: 0.98 } : undefined}
                  onClick={handleStartConversion}
                  disabled={!canConvert}
                  className="flex-1 sm:flex-initial sm:min-w-[260px] inline-flex items-center justify-center gap-2 px-7 py-3 rounded-full text-sm font-bold crimson-hatch text-white transition-all cursor-pointer disabled:opacity-35 disabled:cursor-not-allowed disabled:shadow-none"
                >
                  <Check className="w-4 h-4 stroke-[2.5]" />
                  <span>
                    Convertir a .nup
                    {sizeBreakdown.total > 0
                      ? ` · ${formatBytes(sizeBreakdown.total)}`
                      : ""}
                  </span>
                </motion.button>
              )}
            </AnimatePresence>
          </div>
        </motion.section>

        {/* Error Alert */}
        <AnimatePresence>
          {error && (
            <motion.div
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              className="rounded-2xl border border-[#9E1B24]/25 bg-[#FDF2F2] px-4 py-3.5 flex items-start gap-3 text-xs text-[#9E1B24]"
            >
              <XCircle className="w-4 h-4 shrink-0 mt-0.5" />
              <div className="whitespace-pre-wrap break-words flex-1 font-medium max-h-40 overflow-y-auto pr-1">
                {error}
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        {/* Visual Pipeline Stepper & Live Progress */}
        <AnimatePresence>
          {progress && (isConverting || progress.stage === "done") && (
            <PipelineStepper
              progress={progress}
              isConverting={isConverting}
              hasUpdates={updateFiles.length > 0}
              hasDlcs={dlcFiles.length > 0}
              verifyEnabled={settings.verify_after_pack}
            />
          )}
        </AnimatePresence>

        {/* Result Summary Card */}
        <AnimatePresence>
          {result && (
            <motion.section
              initial={{ opacity: 0, y: 12, scale: 0.99 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: -8 }}
              transition={{ type: "spring", stiffness: 320, damping: 28 }}
              className="rounded-[24px] bento-card p-5 space-y-3.5"
            >
              <div className="flex items-center justify-between gap-2 flex-wrap">
                <div className="flex items-center gap-2.5 text-[#141416]">
                  <span className="w-9 h-9 rounded-xl bg-[#141416] text-white flex items-center justify-center">
                    <FileCheck2 className="w-4 h-4" />
                  </span>
                  <div>
                    <h3 className="text-sm font-bold">
                      ¡Archivo .nup creado y verificado!
                    </h3>
                    <p className="text-[11px] text-[#8A8A8E]">
                      Listo para usar en tu biblioteca
                    </p>
                  </div>
                </div>
                {savedPercent > 0 && (
                  <span className="text-xs font-bold px-3 py-1 rounded-full bg-[#FDF2F2] text-[#9E1B24] tabular-nums">
                    -<NumberFlow value={savedPercent} suffix="% espacio" />
                  </span>
                )}
              </div>

              <p className="text-xs font-mono text-[#141416] bg-[#F4F4F3] rounded-2xl px-3.5 py-2.5 break-all">
                {result.stats.output_path}
              </p>

              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 text-xs tabular-nums">
                <div className="rounded-2xl bg-[#F4F4F3] p-3">
                  <p className="text-[#8A8A8E] text-[11px]">Tamaño final</p>
                  <p className="font-bold text-[#141416] text-sm mt-0.5">
                    {formatBytes(result.stats.final_file_size)}
                  </p>
                </div>
                <div className="rounded-2xl bg-[#F4F4F3] p-3">
                  <p className="text-[#8A8A8E] text-[11px]">Sin comprimir</p>
                  <p className="font-bold text-[#141416] text-sm mt-0.5">
                    {formatBytes(result.stats.uncompressed_bytes)}
                  </p>
                </div>
                <div className="rounded-2xl bg-[#F4F4F3] p-3">
                  <p className="text-[#8A8A8E] text-[11px]">Paquetes unidos</p>
                  <p className="font-bold text-[#141416] text-sm mt-0.5">
                    <NumberFlow value={result.stats.package_count} />{" "}
                    <span className="text-[#8A8A8E] text-xs font-medium">
                      (<NumberFlow value={result.stats.total_files} /> arch.)
                    </span>
                  </p>
                </div>
                <div className="rounded-2xl bg-[#F4F4F3] p-3">
                  <p className="text-[#8A8A8E] text-[11px]">Deduplicados</p>
                  <p className="font-bold text-[#9E1B24] text-sm mt-0.5">
                    <NumberFlow value={result.stats.deduplicated_files} />{" "}
                    <span className="text-xs font-medium">archivos</span>
                  </p>
                </div>
              </div>
            </motion.section>
          )}
        </AnimatePresence>

        {/* Collapsible Technical Logs */}
        <AnimatePresence>
          {logs.length > 0 && (
            <motion.div
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
              className="rounded-[22px] bento-card overflow-hidden"
            >
              <button
                onClick={() => setShowLogs((v) => !v)}
                className="w-full px-5 py-3 flex items-center justify-between text-xs font-semibold text-[#6E6E73] hover:text-[#141416] transition cursor-pointer"
              >
                <span className="inline-flex items-center gap-2 tabular-nums">
                  <Terminal className="w-3.5 h-3.5" />
                  Registro técnico ({logs.length} líneas)
                </span>
                <motion.span
                  animate={{ rotate: showLogs ? 180 : 0 }}
                  transition={{ duration: 0.2 }}
                  className="inline-flex"
                >
                  <ChevronDown className="w-4 h-4" />
                </motion.span>
              </button>
              <AnimatePresence initial={false}>
                {showLogs && (
                  <motion.div
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.2 }}
                    className="overflow-hidden"
                  >
                    <div className="max-h-48 overflow-y-auto bg-[#141416] px-4 py-3 font-mono text-[11px] text-zinc-300 space-y-0.5">
                      {logs.map((line, i) => (
                        <div key={i} className="break-all">
                          {line}
                        </div>
                      ))}
                      <div ref={logEndRef} />
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </motion.div>
          )}
        </AnimatePresence>
      </main>

      {/* Subtle Minimal Footer */}
      <footer className="max-w-5xl w-full mx-auto px-6 py-4 text-[11px] text-[#8A8A8E] flex items-center justify-between">
        <span>NUP v1 (a55uka/nup) · Dedup SHA-256 + Zstd Multi-hilo</span>
        <span className="inline-flex items-center gap-1.5 font-medium text-[#6E6E73]">
          {bootstrap?.nstool_available && (
            <CheckCircle2 className="w-3.5 h-3.5 text-[#141416]" />
          )}
          {bootstrap?.nstool_version ?? "Cargando motor..."}
        </span>
      </footer>

      {/* Animated Verify .nup Modal */}
      <VerifyModal modal={verifyModal} onClose={() => setVerifyModal(null)} />
    </div>
  );
}

export default App;
