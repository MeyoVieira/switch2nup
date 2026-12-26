interface SpinnerProps {
  className?: string;
}

/**
 * 0KB inline SVG ring-resize spinner inspired by `n3r4zzurr0/svg-spinners`.
 * Inherits `currentColor` and hides itself from screen readers when paired with text.
 */
export function RingSpinner({ className = "w-4 h-4" }: SpinnerProps) {
  return (
    <svg
      className={className}
      viewBox="0 0 24 24"
      stroke="currentColor"
      fill="none"
      aria-hidden="true"
    >
      <g className="svg-spinner-ring">
        <circle cx="12" cy="12" r="9.5" strokeWidth="2.5" />
      </g>
    </svg>
  );
}
