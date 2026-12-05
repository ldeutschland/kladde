import { useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { command } from "../platform/native";
import {
  NO_TRANSFERS,
  checkedOverview,
  paced,
  type Overview,
  type Paces,
} from "./transferPace";

export interface Transfers {
  overview: Overview;
  paces: Paces;
}

const EVENT = "transfer-progress";
const BROWSER_EVENT = "kladde-transfers";
const listeners = new Set<() => void>();
let current: Transfers = { overview: NO_TRANSFERS, paces: new Map() };
let detach: (() => void) | null = null;

function receive(value: unknown) {
  const overview = checkedOverview(value);

  current = {
    overview,
    paces: paced(current.paces, overview.files, Date.now()),
  };
  listeners.forEach((listener) => listener());
}

function refresh() {
  return command<unknown>("transfers").then(receive, () => undefined);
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

export function useTransfers() {
  return useSyncExternalStore(subscribe, () => current);
}

export async function retryTransfers() {
  await command("retry_transfers");
  await refresh();
}

export async function pauseTransfers(paused: boolean) {
  await command(paused ? "pause_transfers" : "resume_transfers");
  await refresh();
}
