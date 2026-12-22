import { useCallback, useSyncExternalStore } from "react";
import { command } from "../platform/native";
import type { Notebook } from "../notebook/notebook";
import { checkedPins } from "./pins";
import { offlineSettings, type OfflineMode } from "./offlineSettings";

export interface Pins {
  space: string;
  pins: ReadonlySet<string>;
  mode: OfflineMode;
}

const CHANGED = "kladde-pins";
const listeners = new Set<() => void>();
let current: Pins = { space: "", pins: new Set(), mode: "marked" };

function publish(next: Pins) {
  current = next;
  listeners.forEach((listener) => listener());
}

export async function refreshPins(space: string) {
  const [pins, settings] = await Promise.all([
    command<unknown>("drive_pins", { space }),
    offlineSettings(),
  ]);

  publish({ space, pins: checkedPins(pins), mode: settings.mode });
}

export function announcePins() {
  window.dispatchEvent(new Event(CHANGED));
}

export function watchPins(listener: () => void) {
  window.addEventListener(CHANGED, listener);

  return () => window.removeEventListener(CHANGED, listener);
}

function subscribe(space: string, listener: () => void) {
  const refresh = () => void refreshPins(space).catch(() => undefined);

  const unwatch = watchPins(refresh);

  listeners.add(listener);
  refresh();

  return () => {
    listeners.delete(listener);
    unwatch();
  };
}

export function usePins(drive: Notebook): Pins {
  const watch = useCallback(
    (listener: () => void) => subscribe(drive.id, listener),
    [drive.id],
  );
  const shown = useSyncExternalStore(watch, () => current);

  return shown.space === drive.id
    ? shown
    : { space: drive.id, pins: new Set(), mode: "marked" };
}

export async function keepOffline(drive: Notebook, ids: string[], on: boolean) {
  await command("drive_pin", { space: drive.id, docs: ids, on });
  announcePins();
}

export async function freeUp(drive: Notebook, ids: string[]) {
  const freed = await command<number>("drive_evict", {
    space: drive.id,
    docs: ids,
  });

  announcePins();

  return Number.isSafeInteger(freed) ? freed : 0;
}
