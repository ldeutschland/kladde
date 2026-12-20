import { useEffect, useState, useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Notebook } from "../notebook/notebook";
import { FILE_ID } from "../files/attachments";
import { command } from "../platform/native";
import { applyRemote } from "../sync/sync";
import { noteDocChange } from "./docChanges";
import { localDriveId, openDrive, type OpenedDrive } from "./drive";

interface DriveState {
  drive: Notebook | null;
  adopted: number;
  error: string;
}

interface ChangedDoc {
  space?: unknown;
  id?: unknown;
}

const NOTIFY_MS = 50;

let opening: Promise<OpenedDrive> | null = null;
let changes = 0;
let notifying: ReturnType<typeof setTimeout> | null = null;
let applying = 0;
const watchers = new Set<() => void>();
const appliers = new Set<() => void>();

function changed(drive: Notebook) {
  changes += 1;
  notifying ??= setTimeout(() => {
    notifying = null;
    drive.notify();
    for (const watcher of watchers) watcher();
  }, NOTIFY_MS);
}

function countApplying(delta: 1 | -1) {
  const busy = applying > 0;

  applying += delta;
  if (busy !== applying > 0) appliers.forEach((listener) => listener());
}

function changedFile(drive: Notebook, payload: ChangedDoc | null) {
  const { space, id } = payload ?? {};
  const named = typeof id === "string" && FILE_ID.test(id);

  return space === drive.id && named ? id : null;
}

function follow(drive: Notebook) {
  drive.onSaved = (saved) => saved.forEach((entry) => noteDocChange(entry.id));
  if (!isTauri()) return;
  void listen<ChangedDoc>("sync-doc", ({ payload }) => {
    const id = changedFile(drive, payload);

    if (!id) return;
    countApplying(1);
    void applyRemote(drive, id)
      .then(() => changed(drive))
      .catch(() => undefined)
      .then(() => {
        countApplying(-1);
        noteDocChange(id);
      });
  });
  void listen<ChangedDoc>("drive-card", ({ payload }) => {
    const id = changedFile(drive, payload);

    if (id) noteDocChange(id);
  });
}

function driveSession() {
  opening ??= openDrive().then(
    (opened) => {
      follow(opened.drive);

      return opened;
    },
    (error) => {
      opening = null;
      throw error;
    },
  );

  return opening;
}

export function useDriveChanges() {
  return useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);

      return () => watchers.delete(watcher);
    },
    () => changes,
  );
}

export function useApplyingRemote() {
  return useSyncExternalStore(
    (listener) => {
      appliers.add(listener);

      return () => appliers.delete(listener);
    },
    () => applying > 0,
  );
}

export async function openedDrive() {
  return (await driveSession()).drive;
}

export async function existingDrive() {
  if (!(await localDriveId())) return null;

  return (await driveSession()).drive;
}

const idle = () => () => {};
const still = () => 0;

export function useDrive() {
  const [state, setState] = useState<DriveState>({
    drive: null,
    adopted: 0,
    error: "",
  });

  useEffect(() => {
    let live = true;

    driveSession().then(
      ({ drive, adopted }) => live && setState({ drive, adopted, error: "" }),
      (error) => live && setState((now) => ({ ...now, error: String(error) })),
    );

    return () => {
      live = false;
    };
  }, []);
  useSyncExternalStore(
    state.drive?.subscribe ?? idle,
    state.drive?.snapshot ?? still,
  );

  return state;
}

export type DriveSyncState = "none" | "synced" | "local";

export async function driveSyncState(drive: Notebook): Promise<DriveSyncState> {
  const account = await command<unknown>("account_info", {}).catch(() => null);

  if (!account) return "none";
  const linked = await command<unknown>("account_info", { space: drive.id });

  return linked ? "synced" : "local";
}
