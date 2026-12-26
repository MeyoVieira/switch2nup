import NumberFlow from "@number-flow/react";
import { motion } from "motion/react";
import { Check, Disc3, Layers, PackagePlus, ShieldCheck, Sparkles } from "lucide-react";

import type { ConversionProgressEvent } from "../types";
import { stageLabel } from "../utils";
import { RingSpinner } from "./SvgSpinners";

interface PipelineStepperProps {
  progress: ConversionProgressEvent;
  isConverting: boolean;
  hasUpdates: boolean;
  hasDlcs: boolean;
  verifyEnabled: boolean;
}

const STAGE_ORDER: Record<string, number> = {
  validating: 0,
  extract_base: 0,
  decrypt_base: 0,
  extract_update: 1,
  extract_dlc: 2,
  packing: 3,
  verifying: 4,
  done: 5,
};

export function PipelineStepper({
  progress,
  isConverting,
  hasUpdates,
  hasDlcs,
  verifyEnabled,
}: PipelineStepperProps) {
  const currentStep = STAGE_ORDER[progress.stage] ?? 0;
  const isDone = progress.stage === "done";

  const steps = [
    { id: 0, label: "Base", icon: Disc3, active: true, color: "bg-[#141416] text-white" },
    { id: 1, label: "Updates", icon: Sparkles, active: hasUpdates, color: "bg-[#9E1B24] text-white" },
    { id: 2, label: "DLCs", icon: PackagePlus, active: hasDlcs, color: "bg-[#E58A8A] text-white" },
    { id: 3, label: "Empaquetar .NUP", icon: Layers, active: true, color: "bg-[#141416] text-white" },
    { id: 4, label: "SHA-256", icon: ShieldCheck, active: verifyEnabled, color: "bg-[#F0A841] text-white" },
  ].filter((s) => s.active);

  return (
    <motion.section
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, y: -8 }}
      transition={{ duration: 0.28, ease: [0.22, 1, 0.36, 1] }}
      className="rounded-[24px] bento-card p-5 space-y-4"
    >
      {/* Visual Pipeline Steps */}
      <div className="flex items-center justify-between gap-2 overflow-x-auto pb-0.5">
        {steps.map((step, idx) => {
          const Icon = step.icon;
          const completed = isDone || currentStep > step.id;
          const running = !isDone && currentStep === step.id && isConverting;

          return (
            <div key={step.id} className="flex items-center gap-2 flex-1 min-w-fit">
              <div className="flex items-center gap-2">
                <div
                  className={`relative w-8 h-8 rounded-xl flex items-center justify-center text-xs transition-all duration-200 ${
                    completed
                      ? "bg-[#141416] text-white"
                      : running
                        ? `${step.color} shadow-md`
                        : "bg-[#F4F4F3] text-[#9A9AA0]"
                  }`}
                >
                  {completed ? (
                    <motion.span
                      initial={{ scale: 0.5, opacity: 0 }}
                      animate={{ scale: 1, opacity: 1 }}
                      transition={{ type: "spring", stiffness: 450, damping: 24 }}
                    >
                      <Check className="w-4 h-4" />
                    </motion.span>
                  ) : running ? (
                    <RingSpinner className="w-4 h-4" />
                  ) : (
                    <Icon className="w-4 h-4" />
                  )}
                </div>
                <span
                  className={`text-xs font-semibold whitespace-nowrap ${
                    completed || running ? "text-[#141416]" : "text-[#9A9AA0]"
                  }`}
                >
                  {step.label}
                </span>
              </div>

              {idx < steps.length - 1 && (
                <div className="flex-1 h-1 rounded-full bg-[#EFEFEE] min-w-5 relative overflow-hidden">
                  <motion.div
                    className="absolute inset-y-0 left-0 rounded-full bg-[#141416]"
                    initial={false}
                    animate={{ width: completed ? "100%" : "0%" }}
                    transition={{ duration: 0.35, ease: [0.22, 1, 0.36, 1] }}
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>

      {/* Live Status + Rolling Percentage */}
      <div className="space-y-2.5">
        <div className="flex items-center justify-between gap-3 text-xs">
          <div className="flex items-center gap-2 min-w-0">
            <span className="font-semibold text-[#141416] shrink-0">
              {stageLabel(progress.stage)}
            </span>
            <span className="text-[#8A8A8E] truncate">{progress.message}</span>
          </div>

          <div className="flex items-center gap-3 shrink-0 tabular-nums">
            {progress.processed_files !== null && progress.total_files !== null && (
              <span className="text-[11px] font-mono text-[#8A8A8E]">
                <NumberFlow value={progress.processed_files} />
                <span className="text-[#C4C4C8]"> / </span>
                <NumberFlow value={progress.total_files} />
              </span>
            )}
            <span
              className={`font-bold text-sm ${
                isDone ? "text-[#141416]" : "text-[#9E1B24]"
              }`}
            >
              <NumberFlow value={Math.round(progress.percent)} suffix="%" />
            </span>
          </div>
        </div>

        {/* Clean High-Contrast Pill Track */}
        <div className="w-full h-2.5 rounded-full bg-[#EFEFEE] overflow-hidden">
          <motion.div
            className={`relative h-full rounded-full overflow-hidden ${
              isDone
                ? "bg-[#141416]"
                : "bg-[#9E1B24] progress-shimmer"
            }`}
            initial={{ width: "2%" }}
            animate={{
              width: `${Math.min(100, Math.max(2, progress.percent))}%`,
            }}
            transition={{ type: "spring", stiffness: 120, damping: 24 }}
          />
        </div>
      </div>
    </motion.section>
  );
}
