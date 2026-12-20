import { useEffect, useState } from "react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import type { Ask } from "../ui/dialog";
import {
  ACCOUNT_DRIVE_UNKNOWN,
  connectDrive,
  driveItem,
  localDriveId,
} from "./drive";
import { formatBytes } from "./driveFormat";
import { driveSyncState, type DriveSyncState } from "./useDrive";

function driveBytes(drive: Notebook) {
  return [...drive.pages.values()].reduce(
    (sum, page) =>
      page.kind === "file" && !page.archived
        ? sum + (driveItem(page)?.size ?? 0)
        : sum,
    0,
  );
}

function readableConnectError(error: unknown, t: T) {
  return String(error).includes(ACCOUNT_DRIVE_UNKNOWN)
    ? Error(t("driveAccountUnknown"))
    : error;
}

async function reopenIfReplaced(drive: Notebook) {
  if ((await localDriveId()) !== drive.id) location.reload();
}

async function connectHere(drive: Notebook, t: T) {
  try {
    if (await connectDrive(drive)) await reopenIfReplaced(drive);
  } catch (error) {
    throw readableConnectError(error, t);
  }
}

function useSyncState(drive: Notebook, round: number) {
  const [state, setState] = useState<DriveSyncState>("none");

  useEffect(() => {
    let live = true;

    driveSyncState(drive).then(
      (next) => live && setState(next),
      () => undefined,
    );

    return () => {
      live = false;
    };
  }, [drive, round]);

  return state;
}

export function useDriveConnect(drive: Notebook, ask: Ask, t: T, lang: string) {
  const [round, setRound] = useState(0);
  const [busy, setBusy] = useState(false);
  const state = useSyncState(drive, round);

  async function offer() {
    const size = formatBytes(driveBytes(drive), lang);
    const wanted = await ask(t("driveSyncQuestion"), undefined, {
      detail: t("driveSyncDetail").replace("{size}", size),
      action: t("sync"),
    });

    if (!wanted) return;
    setBusy(true);

    try {
      await connectHere(drive, t);
    } finally {
      setBusy(false);
      setRound((n) => n + 1);
    }
  }

  return { state, busy, offer };
}
