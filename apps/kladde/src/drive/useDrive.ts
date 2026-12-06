import { useEffect, useState, useSyncExternalStore } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Notebook } from "../notebook/notebook";
import { FILE_ID } from "../files/attachments";
import { command } from "../platform/native";
import { applyRemote } from "../sync/sync";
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

let opening: Promise<OpenedDrive> | null = null;
let changes = 0;
const watchers = new Set<() => void>();

function changed(drive: Notebook) {
  changes += 1;
  drive.notify();
  for (const watcher of watchers) watcher();
}

function follow(drive: Notebook) {
  if (!isTauri()) return;
  void listen<ChangedDoc>("sync-doc", ({ payload }) => {
    const { space, id } = payload ?? {};

    if (space !== drive.id || typeof id !== "string" || !FILE_ID.test(id))
      return;
    void applyRemote(drive, id)
      .then(() => changed(drive))
      .catch(() => undefined);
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

export async function driveSyncState(drive: Notebook) {
  const account = await command<unknown>("account_info", {}).catch(() => null);

  if (!account) return "none";
  const linked = await command<unknown>("account_info", { space: drive.id });

  return linked ? "synced" : "local";
}
