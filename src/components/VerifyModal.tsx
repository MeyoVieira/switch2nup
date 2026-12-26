import { useEffect } from "react";
import NumberFlow from "@number-flow/react";
import { AnimatePresence, motion } from "motion/react";
import { CheckCircle2, ShieldCheck, X, XCircle } from "lucide-react";

import type { NupVerifyReport } from "../types";
import { formatBytes } from "../utils";
import { RingSpinner } from "./SvgSpinners";

export interface VerifyModalState {
  path: string;
  report: NupVerifyReport | null;
  error: string | null;
  loading: boolean;
}

interface VerifyModalProps {
  modal: VerifyModalState | null;
  onClose: () => void;
}

export function VerifyModal({ modal, onClose }: VerifyModalProps) {
  useEffect(() => {
    if (!modal) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [modal, onClose]);

  return (
    <AnimatePresence>
      {modal && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.18 }}
          onClick={onClose}
          className="fixed inset-0 bg-[#141416]/45 backdrop-blur-sm flex items-center justify-center p-4 z-50"
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.96, y: 12 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.96, y: 8 }}
            transition={{ type: "spring", stiffness: 420, damping: 32 }}
            onClick={(e) => e.stopPropagation()}
            role="dialog"
            aria-modal="true"
            aria-label="Verificación de archivo .nup"
            className="max-w-lg w-full rounded-[26px] bg-white border border-black/[0.06] p-6 space-y-4 shadow-2xl"
          >
            <div className="flex items-center justify-between">
              <h3 className="text-base font-bold tracking-tight text-[#141416] inline-flex items-center gap-2.5">
                <span className="w-9 h-9 rounded-xl bg-[#141416] text-white flex items-center justify-center">
                  <ShieldCheck className="w-4 h-4" />
                </span>
                Verificación de archivo .nup
              </h3>
              <motion.button
                whileTap={{ scale: 0.92 }}
                onClick={onClose}
                className="w-8 h-8 rounded-full bg-[#F4F4F3] text-[#71717A] hover:text-[#141416] hover:bg-[#EAEAE8] flex items-center justify-center transition cursor-pointer"
                aria-label="Cerrar"
              >
                <X className="w-4 h-4" />
              </motion.button>
            </div>

            <p className="text-[11px] font-mono text-[#6E6E73] break-all bg-[#F4F4F3] rounded-2xl p-3">
              {modal.path}
            </p>

            {modal.loading && (
              <div
                role="status"
                className="py-8 flex flex-col items-center justify-center gap-3 text-xs text-[#6E6E73]"
              >
                <RingSpinner className="w-6 h-6 text-[#9E1B24]" />
                <span>Verificando TOC y SHA-256 de todos los archivos...</span>
              </div>
            )}

            {modal.error && (
              <div className="rounded-2xl bg-[#FDF2F2] border border-[#9E1B24]/20 p-3.5 flex items-start gap-2.5 text-xs text-[#9E1B24]">
                <XCircle className="w-4 h-4 shrink-0 mt-0.5" />
                <span className="break-words">{modal.error}</span>
              </div>
            )}

            {modal.report && (
              <motion.div
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                className="space-y-3 text-xs"
              >
                <div className="rounded-2xl bg-[#141416] p-3.5 text-white flex items-center gap-2.5">
                  <CheckCircle2 className="w-4 h-4 text-[#F0A841] shrink-0" />
                  <span className="truncate">
                    Integridad verificada · UUID{" "}
                    <span className="font-mono text-white/75">
                      {modal.report.uuid_hex}
                    </span>
                  </span>
                </div>

                <div className="grid grid-cols-3 gap-2.5 tabular-nums">
                  <div className="rounded-2xl bg-[#F4F4F3] p-3">
                    <p className="text-[11px] text-[#8A8A8E]">Tamaño</p>
                    <p className="text-[#141416] text-sm font-bold mt-0.5">
                      {formatBytes(modal.report.file_size)}
                    </p>
                  </div>
                  <div className="rounded-2xl bg-[#F4F4F3] p-3">
                    <p className="text-[11px] text-[#8A8A8E]">Archivos</p>
                    <p className="text-[#141416] text-sm font-bold mt-0.5">
                      <NumberFlow value={modal.report.file_count} />
                    </p>
                  </div>
                  <div className="rounded-2xl bg-[#F4F4F3] p-3">
                    <p className="text-[11px] text-[#8A8A8E]">Zstd</p>
                    <p className="text-[#9E1B24] text-sm font-bold mt-0.5">
                      <NumberFlow value={modal.report.zstd_files} />
                    </p>
                  </div>
                </div>

                <div className="space-y-1.5">
                  <p className="text-[#8A8A8E] font-medium">
                    Paquetes contenidos ({modal.report.package_count}):
                  </p>
                  <div className="space-y-1.5 max-h-44 overflow-y-auto pr-1">
                    {modal.report.packages.map((p, i) => (
                      <div
                        key={i}
                        className="rounded-2xl bg-[#F4F4F3] px-3.5 py-2.5 flex items-center justify-between gap-2"
                      >
                        <span className="font-mono font-semibold text-[#141416]">
                          {p.title_id.toUpperCase()}
                        </span>
                        <span className="text-[11px] text-[#6E6E73]">
                          {p.kind.toUpperCase()} · v{p.version}
                          {p.has_exefs ? " · ExeFS" : ""}
                          {p.has_romfs ? " · RomFS" : ""}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              </motion.div>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
