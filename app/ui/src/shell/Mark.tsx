// Labmate's orbit glyph: a tilted ring, a body and an accent dot on the ring.
// Colours come from tokens.css, so the mark follows the theme.

interface MarkProps {
  size: number;
  spinning?: boolean;
}

// The ring is an ellipse (rx 8.5, ry 4) tilted -30 degrees about the centre.
// The dot sits on it, and moves along the same path when spinning.
const RING_TILT = 'rotate(-30 10 10)';
const DOT_START = 'translate(18.5 10)';
const ORBIT = 'M0 0 A8.5 4 0 1 0 -17 0 A8.5 4 0 1 0 0 0 Z';

function prefersReducedMotion(): boolean {
  return typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

export function Mark({ size, spinning = false }: MarkProps) {
  const orbit = spinning && !prefersReducedMotion();
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 20 20"
      role="img"
      aria-label="Labmate"
      className="mark"
    >
      <ellipse
        cx="10"
        cy="10"
        rx="8.5"
        ry="4"
        fill="none"
        strokeWidth="1.1"
        style={{ stroke: 'var(--text-2)' }}
        transform={RING_TILT}
      />
      <circle cx="10" cy="10" r="3.2" style={{ fill: 'var(--accent)' }} />
      <g transform={`${RING_TILT} ${DOT_START}`}>
        <circle r="1.4" style={{ fill: 'var(--accent)' }}>
          {orbit && (
            <animateMotion dur="4s" repeatCount="indefinite" path={ORBIT} />
          )}
        </circle>
      </g>
    </svg>
  );
}
