import { useRef, useState, type PointerEvent } from "react";
import {
  EDGE_GUARD,
  dragged,
  locked,
  resting,
  type Lock,
  type Reach,
} from "./swiping";

const HOLD_MS = 500;
const HOLD_SLOP = 8;

export interface OpenRow {
  id: string;
  offset: number;
}

interface Start {
  x: number;
  y: number;
  base: number;
  lock: Lock;
}

interface RowGestures {
  id: string;
  reach: Reach;
  open: OpenRow | null;
  setOpen: (open: OpenRow | null) => void;
  hold: () => void;
}

function touch(e: PointerEvent<HTMLElement>) {
  return e.pointerType === "touch";
}

export function useRowGestures({
  id,
  reach,
  open,
  setOpen,
  hold,
}: RowGestures) {
  const start = useRef<Start | null>(null);
  const timer = useRef<number | null>(null);
  const handled = useRef(false);
  const [drag, setDrag] = useState<number | null>(null);
  const latest = useRef<number | null>(null);
  const shown = open?.id === id ? open.offset : 0;
  const stopHold = () => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    timer.current = null;
  };
  const finish = () => {
    stopHold();

    if (start.current?.lock === "horizontal" && latest.current !== null) {
      const offset = resting(latest.current, reach);

      setOpen(offset ? { id, offset } : null);
    }

    start.current = null;
    latest.current = null;
    setDrag(null);
  };

  return {
    offset: drag ?? shown,
    consumed: () => {
      const was = handled.current;

      handled.current = false;

      return was;
    },
    close: () => setOpen(null),
    handlers: {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        if (!touch(e)) return;
        handled.current = false;
        start.current = { x: e.clientX, y: e.clientY, base: shown, lock: null };
        timer.current = window.setTimeout(() => {
          handled.current = true;
          start.current = null;
          hold();
        }, HOLD_MS);
      },
      onPointerMove: (e: PointerEvent<HTMLElement>) => {
        const from = start.current;

        if (!from) return;
        const dx = e.clientX - from.x;
        const dy = e.clientY - from.y;

        if (Math.hypot(dx, dy) > HOLD_SLOP) stopHold();
        if (from.x < EDGE_GUARD) return;
        from.lock ??= locked(dx, dy);
        if (from.lock !== "horizontal") return;
        handled.current = true;
        latest.current = dragged(from.base + dx, reach);
        setDrag(latest.current);
      },
      onPointerUp: finish,
      onPointerCancel: finish,
    },
  };
}
