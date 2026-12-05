import { useState } from "react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { exportFile } from "../files/attachments";
import { useAsk } from "../ui/dialog";
import { copyItems } from "./copying";
import { moveItem, renameItem, type DriveItem } from "./drive";
import { driveStep } from "./driveSteps";
import type { DriveShown } from "./DrivePreview";
import { previewKind, type PreviewKind } from "./previewKinds";
import { fileState } from "./revisions";
import type { Guard } from "./guard";
import {
  MAX_IMPORT_FILES,
  TOO_MANY,
  droppedEntries,
  gathered,
  importInto,
  pickedFiles,
  type Incoming,
} from "./importing";

export interface DriveActions {
  open: (item: DriveItem) => void;
  download: (item: DriveItem) => void;
  rename: (item: DriveItem) => void;
  trash: (ids: string[]) => void;
  move: (ids: string[], target: string | null) => void;
  moveTo: (ids: string[]) => void;
  duplicate: (ids: string[]) => void;
  copy: (ids: string[]) => void;
  paste: (target: string | null, moving: boolean) => void;
  copied: number;
}

export async function moveAll(
  drive: Notebook,
  ids: string[],
  target: string | null,
) {
  for (const id of ids) {
    if (id === target) continue;

    try {
      moveItem(drive, id, target);
    } catch {
      continue;
    }
  }

  await drive.flush();
}

async function trashAll(drive: Notebook, ids: string[]) {
  const now = Date.now();

  for (const id of ids) await drive.trashBranch(id, now);
}

function useFileOpening(drive: Notebook, guard: Guard) {
  const [shown, setShown] = useState<DriveShown | null>(null);
  const current = async (item: DriveItem) => {
    const entry = await drive.load(item.id);

    return { entry, revision: fileState(entry).current };
  };
  const download = async (item: DriveItem) => {
    const { entry, revision } = await current(item);

    if (revision) await exportFile(drive, entry, revision.id, item.name);
  };
  const preview = async (item: DriveItem, kind: PreviewKind) => {
    const { entry, revision } = await current(item);

    if (revision) setShown({ entry, revision, name: item.name, kind });
  };
  const openFile = (item: DriveItem) => {
    const kind = previewKind(item);

    guard(() => (kind ? preview(item, kind) : download(item)));
  };

  return {
    shown,
    setShown,
    openFile,
    download: (item: DriveItem) => guard(() => download(item)),
  };
}

function useClipboard(
  drive: Notebook,
  folder: string | null,
  t: T,
  guard: Guard,
) {
  const [copied, setCopied] = useState<string[]>([]);
  const [busy, setBusy] = useState("");
  const copyInto = (ids: string[], target: string | null) =>
    guard(async () => {
      setBusy(t("driveCopying").replace("{count}", String(ids.length)));

      try {
        await copyItems(drive, ids, target, t("driveCopyWord"));
      } catch (error) {
        throw readable(error, t);
      } finally {
        setBusy("");
      }
    });
  const paste = (target: string | null, moving: boolean) => {
    if (!copied.length) return;
    if (!moving) return copyInto(copied, target);
    setCopied([]);
    guard(() => moveAll(drive, copied, target));
  };

  return {
    busy,
    copied: copied.length,
    copy: setCopied,
    duplicate: (ids: string[]) => copyInto(ids, folder),
    paste,
  };
}

export function useDriveActions(
  drive: Notebook,
  folder: string | null,
  open: (step: string) => void,
  t: T,
  guard: Guard,
) {
  const [ask, asking] = useAsk(t);
  const [moving, setMoving] = useState<string[] | null>(null);
  const files = useFileOpening(drive, guard);
  const { busy, ...clipboard } = useClipboard(drive, folder, t, guard);
  const actions: DriveActions = {
    open: (item) =>
      item.kind === "folder" ? open(driveStep(item.id)) : files.openFile(item),
    download: files.download,
    rename: (item) =>
      guard(async () => {
        const name = await ask(t("rename"), item.name);

        if (name?.trim()) await renameItem(drive, item.id, name);
      }),
    trash: (ids) => guard(() => trashAll(drive, ids)),
    move: (ids, target) => guard(() => moveAll(drive, ids, target)),
    moveTo: setMoving,
    ...clipboard,
  };

  return {
    actions,
    ask,
    asking,
    busy,
    moving,
    stopMoving: () => setMoving(null),
    shown: files.shown,
    setShown: files.setShown,
  };
}

function readable(error: unknown, t: T) {
  return String(error).includes(TOO_MANY)
    ? Error(t("driveTooMany").replace("{count}", String(MAX_IMPORT_FILES)))
    : error;
}

export function useImport(drive: Notebook, t: T, guard: Guard) {
  const [busy, setBusy] = useState("");
  const left = (count: number) =>
    setBusy(t("driveAdding").replace("{count}", String(count)));
  const run = (collect: () => Promise<Incoming[]>, target: string | null) =>
    guard(async () => {
      try {
        await importInto(drive, await collect(), target, left);
      } catch (error) {
        throw readable(error, t);
      } finally {
        setBusy("");
      }
    });

  return {
    busy,
    picked: (picked: File[], target: string | null) =>
      run(async () => pickedFiles(picked), target),
    dropped: (transfer: DataTransfer, target: string | null) => {
      const entries = droppedEntries(transfer);
      const loose = Array.from(transfer.files);

      run(
        async () => (entries.length ? gathered(entries) : pickedFiles(loose)),
        target,
      );
    },
  };
}
