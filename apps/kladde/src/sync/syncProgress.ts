import { useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { T } from "../locale/locale";

export interface SpaceProgress {
  done: number;
  total: number;
}

const EVENT = "sync-progress";
const BROWSER_EVENT = "kladde-sync-progress";
const SHOWN_FROM = 10;
const FULL = 100;
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const listeners = new Set<() => void>();
let current: ReadonlyMap<string, SpaceProgress> = new Map();
let detach: (() => void) | null = null;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

export function checkedProgress(value: unknown) {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const done = count(raw.done);
  const total = count(raw.total);

  if (typeof raw.space !== "string" || !ID.test(raw.space)) return null;
  if (typeof raw.syncing !== "boolean" || done === null || total === null)
    return null;

  return {
    space: raw.space,
    syncing: raw.syncing,
    progress: { done: Math.min(done, total), total },
  };
}

function receive(value: unknown) {
  const checked = checkedProgress(value);

  if (!checked) return;
  const next = new Map(current);

  if (checked.syncing) next.set(checked.space, checked.progress);
  else next.delete(checked.space);
  current = next;
  listeners.forEach((listener) => listener());
}

function attach() {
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
    current = new Map();
  };
}

export function useSyncProgress() {
  return useSyncExternalStore(subscribe, () => current);
}

export function shownProgress(progress: SpaceProgress | undefined) {
  return progress && progress.total >= SHOWN_FROM ? progress : null;
}

export function combinedProgress(all: ReadonlyMap<string, SpaceProgress>) {
  let done = 0;
  let total = 0;

  for (const progress of all.values()) {
    done += progress.done;
    total += progress.total;
  }

  return shownProgress({ done, total });
}

export function percentOf(progress: SpaceProgress) {
  return Math.floor((progress.done / progress.total) * FULL);
}

export function withPercent(t: T, progress: SpaceProgress) {
  return t("syncingPercent").replace("{percent}", String(percentOf(progress)));
}

export function barePercent(t: T, progress: SpaceProgress) {
  return t("syncPercent").replace("{percent}", String(percentOf(progress)));
}

export function progressDetail(t: T, progress: SpaceProgress, lang?: string) {
  const number = new Intl.NumberFormat(lang);

  return t("syncProgressDetail")
    .replace("{done}", number.format(progress.done))
    .replace("{total}", number.format(progress.total));
}
