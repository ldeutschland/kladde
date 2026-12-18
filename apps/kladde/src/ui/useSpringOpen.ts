import { useEffect, useRef } from "react";

export const SPRING_DELAY_MS = 600;

export function useSpringOpen() {
  const pending = useRef<{ key: string; timer: number } | null>(null);

  useEffect(() => () => clearTimeout(pending.current?.timer), []);

  function stop() {
    clearTimeout(pending.current?.timer);
    pending.current = null;
  }

  function start(key: string, open: () => void) {
    if (pending.current?.key === key) return;
    stop();
    const timer = window.setTimeout(() => {
      pending.current = null;
      open();
    }, SPRING_DELAY_MS);

    pending.current = { key, timer };
  }

  return { start, stop };
}
