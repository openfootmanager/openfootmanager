import { useEffect, useId, useState } from "react";

/** One lap of the word play, in 40 ms ticks: about 15 seconds. */
const LAP = 380;
const TICK_MS = 40;
/** Where each letter of UFUT sits once the U has stepped aside. */
const LETTER_X = [55, 85, 115, 145];
const LETTERS = ["U", "F", "U", "T"];
const LINES = [
  { text: "ULTIMATE", y: 80 },
  { text: "FUT", y: 110 },
  { text: "MANAGER", y: 140 },
];

const clamp01 = (x: number) => Math.min(1, Math.max(0, x));

/** The brand's own words are not translated: they are the product's name. */
function frame(tick: number) {
  const c = tick % LAP;
  const ss = (a: number, b: number) => {
    const x = clamp01((c - a) / (b - a));
    return x * x * (3 - 2 * x);
  };
  const split = ss(40, 60) - ss(350, 368);
  const letters = LETTERS.map((_, n) => {
    const enter = n === 0 ? 1 : ss(44 + 5 * n, 62 + 5 * n);
    const kick1 = ss(112 + 4 * n, 134 + 4 * n);
    const back = ss(244 + 4 * n, 262 + 4 * n);
    const kick2 = n === 0 ? 0 : ss(330 + 3 * n, 348 + 3 * n);
    const side = n % 2 ? 1 : -1;
    let dx = 0;
    let dy = 0;
    let rot = 0;
    if (c < 100) dx = 18 * (1 - enter);
    else if (c < 200) {
      dx = 55 * kick1;
      dy = -45 * kick1;
      rot = 140 * kick1 * side;
    } else if (c < 320) dy = -26 * (1 - back);
    else {
      dx = 55 * kick2;
      dy = 40 * kick2;
      rot = -140 * kick2 * side;
    }
    const x = n === 0 ? 100 + (LETTER_X[0] - 100) * split : LETTER_X[n];
    const y = n === 0 ? 132 - 10 * split : 122;
    return {
      transform: `translate(${(x + dx).toFixed(1)} ${(y + dy).toFixed(1)}) rotate(${rot.toFixed(1)})`,
      opacity: clamp01(enter - kick1 + back - kick2),
    };
  });
  const lines = LINES.map((line, j) => {
    const enter = ss(150 + 8 * j, 172 + 8 * j);
    const exit = ss(204 + 8 * j, 226 + 8 * j);
    return {
      transform: `translate(${(100 + 70 * exit).toFixed(1)} ${(line.y + 12 * (1 - enter) - 20 * exit).toFixed(1)}) rotate(${((j % 2 ? 1 : -1) * 25 * exit).toFixed(1)})`,
      opacity: clamp01(enter - exit),
    };
  });
  return { bigU: 104 - 42 * split, letters, lines };
}

interface UfutLoaderProps {
  /** Side of the square, in CSS length (default 10rem). */
  size?: string;
  className?: string;
}

/**
 * The loading mark: the UFUT ring, and inside it the word play U, UFUT, ULTIMATE FUT MANAGER, UFUT,
 * U. Under reduced motion it stands still on UFUT.
 */
export function UfutLoader({ size = "10rem", className = "" }: UfutLoaderProps) {
  const gold = `ufut-load-${useId().replace(/:/g, "")}`;
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) {
      setTick(70);
      return;
    }
    const timer = window.setInterval(() => setTick((t) => t + 1), TICK_MS);
    return () => window.clearInterval(timer);
  }, []);

  const { bigU, letters, lines } = frame(tick);
  return (
    <svg viewBox="0 0 200 200" width={size} height={size} className={className} aria-hidden="true">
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
        className="motion-safe:animate-[spin_2.4s_linear_infinite]"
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
      <g
        fill={`url(#${gold})`}
        textAnchor="middle"
        style={{ fontFamily: "var(--font-heading)", fontWeight: 700 }}
      >
        {LETTERS.map((letter, n) => (
          // The four letters never reorder, so the position is their identity.
          // biome-ignore lint/suspicious/noArrayIndexKey: fixed list
          <text
            key={n}
            transform={letters[n].transform}
            opacity={letters[n].opacity}
            fontSize={n === 0 ? bigU : 62}
          >
            {letter}
          </text>
        ))}
        {LINES.map((line, j) => (
          <text
            key={line.text}
            transform={lines[j].transform}
            opacity={lines[j].opacity}
            fontSize={30}
            letterSpacing={1.5}
          >
            {line.text}
          </text>
        ))}
      </g>
    </svg>
  );
}
