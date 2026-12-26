import { type ReactNode } from "react";
import { motion } from "motion/react";

interface SpotlightCardProps {
  children: ReactNode;
  className?: string;
  delay?: number;
}

/**
 * Clean white Swiss-bento card with whisper-soft elevation and smooth spring entry.
 */
export function SpotlightCard({
  children,
  className = "",
  delay = 0,
}: SpotlightCardProps) {
  return (
    <motion.section
      initial={{ opacity: 0, y: 12 }}
      animate={{ opacity: 1, y: 0 }}
      whileHover={{ y: -2 }}
      transition={{ duration: 0.28, delay, ease: [0.22, 1, 0.36, 1] }}
      className={`relative overflow-hidden rounded-[24px] bento-card transition-shadow duration-200 hover:shadow-[0_12px_28px_-14px_rgba(20,20,22,0.16)] ${className}`}
    >
      <div className="relative z-10 h-full flex flex-col justify-between">
        {children}
      </div>
    </motion.section>
  );
}
