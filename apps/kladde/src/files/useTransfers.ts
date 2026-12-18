import { useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { command } from "../platform/native";
import {
  NO_TRANSFERS,
  checkedOverview,
  nextPace,
  paced,
  samePaces,
  type Direction,
  type Overview,
  type Pace,
  type Paces,
} from "./transferPace";
import { NO_JOBS, checkedJobs, type JobList } from "./transferJobs";

export interface Transfers {
  overview: Overview;
  paces: Paces;
  pace: Pace | undefined;
  jobs: JobList;
}

const EVENT = "transfer-progress";
const JOBS_EVENT = "transfer-jobs";
const BROWSER_EVENT = "kladde-transfers";
const STALL_CHECK_MS = 1000;
const listeners = new Set<() => void>();
let current: Transfers = {
  overview: NO_TRANSFERS,
  paces: new Map(),
  pace: undefined,
  jobs: NO_JOBS,
};
let detach: (() => void) | null = null;

function notify() {
  listeners.forEach((listener) => listener());
}

function wholePace(last: Pace | undefined, overview: Overview, now: number) {
  return overview.total ? nextPace(last, overview.done, now) : undefined;
}

function receive(value: unknown) {
  const overview = checkedOverview(value);
  const now = Date.now();

  current = {
    ...current,
    overview,
    paces: paced(current.paces, overview.files, now),
    pace: wholePace(current.pace, overview, now),
  };
  notify();
}

function checkStalls() {
  const { overview, paces, pace } = current;

  if (!overview.files.length && !overview.total) return;
  const now = Date.now();
  const next = paced(paces, overview.files, now);
  const whole = wholePace(pace, overview, now);

  if (samePaces(paces, next) && whole === pace) return;
  current = { ...current, paces: next, pace: whole };
  notify();
}

function receiveJobs(value: unknown) {
  current = { ...current, jobs: checkedJobs(value) };
  notify();
}

function refresh() {
  return command<unknown>("transfers").then(receive, () => undefined);
}

function refreshJobs() {
  return command<unknown>("transfer_jobs").then(receiveJobs, () => undefined);
}

function attachBrowser() {
  const browser = (event: Event) => {
    receive((event as CustomEvent).detail);
    void refreshJobs();
  };

  window.addEventListener(BROWSER_EVENT, browser);

  return () => window.removeEventListener(BROWSER_EVENT, browser);
}

function attach() {
  const checking = window.setInterval(checkStalls, STALL_CHECK_MS);
  const detachEvents = attachEvents();

  return () => {
    window.clearInterval(checking);
    detachEvents();
  };
}

function attachEvents() {
  void refresh();
  void refreshJobs();

  if (!isTauri()) return attachBrowser();
  let live = true;
  const attached = [
    listen<unknown>(EVENT, (event) => {
      if (live) receive(event.payload);
    }),
    listen<unknown>(JOBS_EVENT, () => {
      if (live) void refreshJobs();
    }),
  ];

  return () => {
    live = false;
    attached.forEach((listening) => void listening.then((stop) => stop()));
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

export type FileAction = "pause" | "resume" | "retry";

const FILE_COMMANDS: Record<FileAction, string> = {
  pause: "pause_file_transfer",
  resume: "resume_file_transfer",
  retry: "retry_file_transfer",
};

export async function changeFileTransfer(
  action: FileAction,
  doc: string,
  direction: Direction,
) {
  await command(FILE_COMMANDS[action], { doc, direction });
  await Promise.all([refresh(), refreshJobs()]);
}

export async function cancelFileTransfer(doc: string) {
  await command("cancel_file_transfer", { doc });
  await Promise.all([refresh(), refreshJobs()]);
}

export async function refreshTransfers() {
  await Promise.all([refresh(), refreshJobs()]);
}
