import { useSyncExternalStore } from "react";

const changes = new Map<string, number>();
const watchers = new Set<() => void>();

export function noteDocChange(id: string) {
  changes.set(id, (changes.get(id) ?? 0) + 1);
  for (const watcher of watchers) watcher();
}

function watch(watcher: () => void) {
  watchers.add(watcher);

  return () => {
    watchers.delete(watcher);
  };
}

export function useDocChanges(id: string) {
  return useSyncExternalStore(watch, () => changes.get(id) ?? 0);
}
