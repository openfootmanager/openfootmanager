import { useId } from "react";

interface UfutMarkProps {
  /** Side of the square, in CSS length (default 4rem). */
  size?: string;
  className?: string;
  /** The gold arc turns slowly; off by default and always off under reduced motion. */
  spin?: boolean;
  /** A text for screen readers; without one the mark is decorative. */
  label?: string;
}

/** The UFUT symbol: a minute-clock ring in shiny gold with the "U" in the middle. */
export function UfutMark({ size = "4rem", className = "", spin = false, label }: UfutMarkProps) {
  const gold = `ufut-gold-${useId().replace(/:/g, "")}`;
  return (
    <svg
      viewBox="0 0 200 200"
      width={size}
      height={size}
      className={className}
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      <defs>
        <linearGradient id={gold} gradientUnits="userSpaceOnUse" x1="20" y1="10" x2="180" y2="190">
          <stop offset="0" style={{ stopColor: "var(--color-accent-50)" }} />
          <stop offset="0.25" style={{ stopColor: "var(--color-accent-300)" }} />
          <stop offset="0.5" style={{ stopColor: "var(--color-accent-500)" }} />
          <stop offset="0.62" style={{ stopColor: "var(--color-accent-100)" }} />
          <stop offset="0.8" style={{ stopColor: "var(--color-accent-600)" }} />
          <stop offset="1" style={{ stopColor: "var(--color-accent-800)" }} />
        </linearGradient>
      </defs>
      <circle
        cx="100"
        cy="100"
        r="84"
        fill="none"
        strokeWidth="6"
        strokeDasharray="2 6.797"
        style={{ stroke: "var(--color-on-brand)", strokeOpacity: 0.6 }}
      />
      <g
        className={spin ? "motion-safe:animate-[spin_2.4s_linear_infinite]" : undefined}
        style={{ transformOrigin: "100px 100px" }}
      >
        <circle
          cx="100"
          cy="100"
          r="84"
          fill="none"
          stroke={`url(#${gold})`}
          strokeWidth="10"
          strokeLinecap="round"
          strokeDasharray="396 132"
          transform="rotate(-90 100 100)"
        />
      </g>
      <path
        d="M80.5 59V105A19.5 19.5 0 0 0 119.5 105V59"
        fill="none"
        stroke={`url(#${gold})`}
        strokeWidth="15"
      />
    </svg>
  );
}
