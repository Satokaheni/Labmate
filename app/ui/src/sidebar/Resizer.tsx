// The sidebar's drag handle: a focusable separator. Dragging resizes as it moves and saves on release;
// the arrow keys resize and save at once.
import { useRef, type PointerEvent } from 'react';
import { SIDEBAR_MAX, SIDEBAR_MIN, clampWidth, stepWidth } from './prefs';

interface Props {
  width: number;
  /** While dragging: the view follows, nothing is saved yet. */
  onChange: (px: number) => void;
  /** The width is final: it is saved. */
  onCommit: (px: number) => void;
}

export function Resizer({ width, onChange, onCommit }: Props) {
  const drag = useRef<{ x: number; start: number; last: number } | null>(null);

  const release = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    drag.current = null;
    if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
    if (d) onCommit(d.last);
  };

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize sidebar"
      aria-valuemin={SIDEBAR_MIN}
      aria-valuemax={SIDEBAR_MAX}
      aria-valuenow={width}
      tabIndex={0}
      className="resizer"
      onPointerDown={(e) => {
        // A press on the handle is a drag, not a text selection.
        e.preventDefault();
        e.currentTarget.setPointerCapture?.(e.pointerId);
        drag.current = { x: e.clientX, start: width, last: width };
      }}
      onPointerMove={(e) => {
        const d = drag.current;
        if (!d) return;
        d.last = clampWidth(d.start + e.clientX - d.x);
        onChange(d.last);
      }}
      onPointerUp={release}
      onPointerCancel={release}
      onKeyDown={(e) => {
        const next = stepWidth(width, e.key, e.shiftKey);
        if (next === null) return;
        e.preventDefault();
        onCommit(next);
      }}
    />
  );
}
