import NumberFlow from "@number-flow/react";
import { AnimatePresence, motion } from "motion/react";
import { ArrowDownToLine, Sparkles, X } from "lucide-react";

import { RingSpinner } from "./SvgSpinners";

export interface AvailableUpdateInfo {
  version: string;
  currentVersion: string;
  notes: string | null;
}

interface UpdateBannerProps {
  update: AvailableUpdateInfo | null;
  installing: boolean;
  downloadPercent: number | null;
  onInstall: () => void;
  onDismiss: () => void;
}

export function UpdateBanner({
  update,
  installing,
  downloadPercent,
  onInstall,
  onDismiss,
}: UpdateBannerProps) {
  return (
    <AnimatePresence>
      {update && (
        <motion.div
          initial={{ opacity: 0, y: -10, scale: 0.99 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: -8, scale: 0.99 }}
          transition={{ type: "spring", stiffness: 360, damping: 30 }}
          className="rounded-[22px] bento-dark text-white px-5 py-3.5 space-y-2.5"
        >
          <div className="flex items-center justify-between gap-3 flex-wrap">
            <div className="flex items-center gap-3 min-w-0">
              <div className="w-9 h-9 rounded-xl bg-[#9E1B24] text-white flex items-center justify-center shrink-0">
                <Sparkles className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="flex items-center gap-2 flex-wrap">
                  <p className="text-xs font-bold text-white">
                    Nueva versión disponible
                  </p>
                  <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-white/15 text-white/90">
                    v{update.currentVersion} → v{update.version}
                  </span>
                </div>
                {update.notes && (
                  <p className="text-[11px] text-white/60 truncate max-w-md mt-0.5">
                    {update.notes}
                  </p>
                )}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <motion.button
                whileTap={{ scale: 0.97 }}
                onClick={onInstall}
                disabled={installing}
                className="inline-flex items-center gap-1.5 px-4 py-2 rounded-full text-xs font-bold crimson-hatch text-white transition cursor-pointer disabled:opacity-70"
              >
                {installing ? (
                  <>
                    <RingSpinner className="w-3.5 h-3.5" />
                    <span>
                      {downloadPercent !== null ? (
                        <>
                          Descargando{" "}
                          <NumberFlow
                            value={Math.round(downloadPercent)}
                            suffix="%"
                          />
                        </>
                      ) : (
                        "Instalando..."
                      )}
                    </span>
                  </>
                ) : (
                  <>
                    <ArrowDownToLine className="w-3.5 h-3.5" />
                    <span>Actualizar ahora</span>
                  </>
                )}
              </motion.button>

              {!installing && (
                <button
                  onClick={onDismiss}
                  className="w-8 h-8 rounded-full bg-white/10 hover:bg-white/20 text-white/70 hover:text-white flex items-center justify-center transition cursor-pointer"
                  aria-label="Ocultar aviso de actualización"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
          </div>

          {installing && downloadPercent !== null && (
            <div className="w-full h-1.5 rounded-full bg-white/15 overflow-hidden">
              <motion.div
                className="h-full rounded-full bg-[#F0A841]"
                initial={{ width: "2%" }}
                animate={{
                  width: `${Math.min(100, Math.max(2, downloadPercent))}%`,
                }}
                transition={{ type: "spring", stiffness: 140, damping: 24 }}
              />
            </div>
          )}
        </motion.div>
      )}
    </AnimatePresence>
  );
}
