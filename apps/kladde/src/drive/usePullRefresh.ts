import { useEffect, useState, type RefObject } from "react";

const PULL_LIMIT = 90;
const PULL_TRIGGER = 64;
const RESISTANCE = 0.5;

export function usePullRefresh(
  view: RefObject<HTMLElement | null>,
  refresh: (() => Promise<unknown>) | null,
) {
  const [pull, setPull] = useState(0);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const element = view.current;

    if (!element || !refresh) return;
    let start: number | null = null;
    let distance = 0;
    const began = (e: TouchEvent) => {
      start = element.scrollTop <= 0 ? (e.touches[0]?.clientY ?? null) : null;
      distance = 0;
    };
    const moved = (e: TouchEvent) => {
      if (start === null) return;
      distance = Math.max(0, (e.touches[0].clientY - start) * RESISTANCE);
      setPull(Math.min(PULL_LIMIT, distance));
    };
    const ended = () => {
      if (start !== null && distance >= PULL_TRIGGER) {
        setBusy(true);
        void refresh()
          .catch(() => undefined)
          .finally(() => setBusy(false));
      }

      start = null;
      setPull(0);
    };

    element.addEventListener("touchstart", began, { passive: true });
    element.addEventListener("touchmove", moved, { passive: true });
    element.addEventListener("touchend", ended);
    element.addEventListener("touchcancel", ended);

    return () => {
      element.removeEventListener("touchstart", began);
      element.removeEventListener("touchmove", moved);
      element.removeEventListener("touchend", ended);
      element.removeEventListener("touchcancel", ended);
    };
  }, [view, refresh]);

  return { pull, busy };
}
