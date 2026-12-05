import { useEffect } from "react";

const STEP_DISTANCE = 70;
const STEP_SLANT = 40;

export function useSwipeStep(step: ((direction: 1 | -1) => void) | null) {
  useEffect(() => {
    if (!step) return;
    let start: { x: number; y: number } | null = null;
    const began = (e: TouchEvent) => {
      start =
        e.touches.length === 1
          ? { x: e.touches[0].clientX, y: e.touches[0].clientY }
          : null;
    };
    const ended = (e: TouchEvent) => {
      const touch = e.changedTouches[0];

      if (!start || !touch) return;
      const dx = touch.clientX - start.x;
      const dy = touch.clientY - start.y;

      start = null;
      if (Math.abs(dx) < STEP_DISTANCE || Math.abs(dy) > STEP_SLANT) return;
      step(dx < 0 ? 1 : -1);
    };

    window.addEventListener("touchstart", began, { capture: true });
    window.addEventListener("touchend", ended, { capture: true });

    return () => {
      window.removeEventListener("touchstart", began, { capture: true });
      window.removeEventListener("touchend", ended, { capture: true });
    };
  }, [step]);
}
