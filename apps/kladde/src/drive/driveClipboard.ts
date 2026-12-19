import { useSyncExternalStore } from "react";

interface Copied {
  drive: string;
  ids: readonly string[];
}

const NOTHING_COPIED: Copied = { drive: "", ids: [] };
const listeners = new Set<() => void>();
let copied = NOTHING_COPIED;

function publish(next: Copied) {
  copied = next;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);

  return () => {
    listeners.delete(listener);
  };
}

export function rememberCopied(drive: string, ids: string[]) {
  publish(ids.length ? { drive, ids: [...new Set(ids)] } : NOTHING_COPIED);
}

export function forgetCopied() {
  if (copied !== NOTHING_COPIED) publish(NOTHING_COPIED);
}

export function useCopied(drive: string) {
  const shown = useSyncExternalStore(subscribe, () => copied);

  return shown.drive === drive ? shown.ids : NOTHING_COPIED.ids;
}
