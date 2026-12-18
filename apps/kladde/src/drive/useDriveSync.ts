import { useEffect, useState, useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { command } from "../platform/native";
import {
  NO_DRIVE_SYNC,
  checkedDriveSync,
  driveStatus,
  type DriveSyncReport,
} from "./syncReport";

const EVENT = "drive-sync";
const BROWSER_EVENT = "kladde-drive-sync";
const SHOWN_AFTER_MS = 600;
const listeners = new Set<() => void>();
let current: DriveSyncReport = NO_DRIVE_SYNC;
let detach: (() => void) | null = null;

function receive(value: unknown) {
  current = checkedDriveSync(value);
  listeners.forEach((listener) => listener());
}

function refresh() {
  return command<unknown>("drive_sync_status").then(receive, () => undefined);
}

function attach() {
  void refresh();

  if (!isTauri()) {
    const browser = (event: Event) => receive((event as CustomEvent).detail);

    window.addEventListener(BROWSER_EVENT, browser);

    return () => window.removeEventListener(BROWSER_EVENT, browser);
  }

  let live = true;
  const attached = listen<unknown>(EVENT, (event) => {
    if (live) receive(event.payload);
  });

  return () => {
    live = false;
    void attached.then((stop) => stop());
  };
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  detach ??= attach();

  return () => {
    listeners.delete(listener);
    if (listeners.size) return;
    detach?.();
    detach = null;
  };
}

function useLongSyncing(syncing: boolean) {
  const [long, setLong] = useState(false);

  useEffect(() => {
    if (!syncing) {
      setLong(false);

      return;
    }

    const shown = setTimeout(() => setLong(true), SHOWN_AFTER_MS);

    return () => clearTimeout(shown);
  }, [syncing]);

  return long;
}

export function useDriveSyncReport() {
  return useSyncExternalStore(subscribe, () => current);
}

export function useDriveSync(drive: string) {
  const report = useDriveSyncReport();
  const long = useLongSyncing(report.space === drive && report.syncing);

  return driveStatus(long ? report : { ...report, syncing: false }, drive);
}

export async function syncDriveNow(drive: string) {
  await command("sync_now", { space: drive });
  await refresh();
}
