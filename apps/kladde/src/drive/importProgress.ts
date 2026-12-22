import { useSyncExternalStore } from "react";

export interface ImportProgress {
  files: number;
  left: number;
  preparing: boolean;
}

export interface ImportHandle {
  signal: AbortSignal;
  counted: (files: number) => void;
  left: (count: number) => void;
  end: () => void;
}

interface Running extends ImportProgress {
  controller: AbortController;
}

export const NO_IMPORT: ImportProgress = {
  files: 0,
  left: 0,
  preparing: false,
};

const running = new Map<number, Running>();
const listeners = new Set<() => void>();
const waiting = new Set<() => void>();
let current = NO_IMPORT;
let problem = "";
let made = 0;

function summed(): ImportProgress {
  const all = [...running.values()];

  if (!all.length) return NO_IMPORT;

  return {
    files: all.reduce((sum, entry) => sum + entry.files, 0),
    left: all.reduce((sum, entry) => sum + entry.left, 0),
    preparing: all.some((entry) => entry.preparing),
  };
}

function announce() {
  listeners.forEach((listener) => listener());
}

function changed() {
  current = summed();
  announce();
  if (running.size) return;
  waiting.forEach((resolve) => resolve());
  waiting.clear();
}

function update(id: number, next: Partial<ImportProgress>) {
  const entry = running.get(id);

  if (!entry) return;
  running.set(id, { ...entry, ...next });
  changed();
}

export function beginImport(): ImportHandle {
  const id = made++;
  const controller = new AbortController();

  running.set(id, { files: 0, left: 0, preparing: true, controller });
  changed();

  return {
    signal: controller.signal,
    counted: (files) => update(id, { files, left: files, preparing: false }),
    left: (count) => update(id, { left: count }),
    end: () => {
      running.delete(id);
      changed();
    },
  };
}

export function stopImports() {
  running.forEach((entry) => entry.controller.abort());
}

export function whenImportsEnd() {
  if (!running.size) return Promise.resolve();

  return new Promise<void>((resolve) => waiting.add(resolve));
}

export function importShare(progress: ImportProgress) {
  if (!progress.files) return 0;

  return (progress.files - progress.left) / progress.files;
}

function subscribe(listener: () => void) {
  listeners.add(listener);

  return () => listeners.delete(listener);
}

export function useImportProgress() {
  return useSyncExternalStore(subscribe, () => current);
}

export function reportImportProblem(text: string) {
  problem = text;
  announce();
}

export function useImportProblem() {
  return useSyncExternalStore(subscribe, () => problem);
}
