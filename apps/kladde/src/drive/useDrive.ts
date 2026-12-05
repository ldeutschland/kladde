import { useEffect, useState, useSyncExternalStore } from "react";
import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { localDriveId, openDrive, type OpenedDrive } from "./drive";

interface DriveState {
  drive: Notebook | null;
  adopted: number;
  error: string;
}

let opening: Promise<OpenedDrive> | null = null;

function driveSession() {
  opening ??= openDrive().catch((error) => {
    opening = null;
    throw error;
  });

  return opening;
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
