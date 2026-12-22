import { useState } from "react";
import type { T, Word } from "../locale/locale";
import { treeParent, type Entry, type Notebook } from "../notebook/notebook";
import { exportFile } from "../files/attachments";
import { useAsk } from "../ui/dialog";
import { copyItems, movedName, nameKey, takenNames } from "./copying";
import { forgetCopied, rememberCopied, useCopied } from "./driveClipboard";
import { exportFolder } from "./exporting";
import {
  NO_ROOM,
  TOO_LARGE,
  driveItem,
  folderName,
  moveItem,
  renameItem,
  type DriveItem,
} from "./drive";
import { oneLevelUp, type Target } from "./moveTargets";
import { driveStep } from "./driveSteps";
import type { DriveShown } from "./DrivePreview";
import { previewKind, quickLookable, type PreviewKind } from "./previewKinds";
import { command } from "../platform/native";
import { MAX_FILE_BYTES, fileState, type Revision } from "./revisions";
import { problemText, type Guard } from "./guard";
import { pinOf, type PinState } from "./pins";
import { freeUp, keepOffline, usePins } from "./usePins";
import {
  MAX_IMPORT_FILES,
  TOO_MANY,
  droppedEntries,
  gathered,
  importInto,
  importPicked,
  pickedFiles,
  type Incoming,
} from "./importing";
import { missedPicks, pickNative, type PickSource } from "./nativePicking";
import { bytesBelow, keepTransferring } from "./keepTransferring";
import {
  beginImport,
  reportImportProblem,
  type ImportHandle,
} from "./importProgress";
import { isFixedDriveFolder } from "./fixedDriveFolders";
import { removeItems } from "./removing";
import { copyDriveLink } from "./driveLinkCopy";
import type { Step } from "./driveUndo";
import {
  recorded,
  recordedCreationStep,
  recordedStep,
  undoStep,
} from "./useDriveUndo";

export interface DriveActions {
  open: (item: DriveItem) => void;
  download: (item: DriveItem) => void;
  rename: (item: DriveItem) => void;
  trash: (ids: string[]) => void;
  move: (ids: string[], target: string | null) => void;
  moveTo: (ids: string[]) => void;
  levelUp: (ids: string[]) => LevelUp | null;
  duplicate: (ids: string[]) => void;
  copy: (ids: string[]) => void;
  stopCopying: () => void;
  paste: (target: string | null, moving: boolean) => void;
  copied: number;
  exportFolder: (item: DriveItem) => void;
  uploadInto: (folder: string) => void;
  newVersion: (item: DriveItem) => void;
  versionFrom: (item: DriveItem, file: File) => void;
  versions: (item: DriveItem) => void;
  copyLink: (item: DriveItem) => void;
  excludeFromAi: (item: DriveItem) => void;
  pinState: (id: string) => PinState;
  keepsAll: boolean;
  keepOffline: (ids: string[], on: boolean) => void;
  freeUp: (ids: string[]) => void;
  fixed: (id: string) => boolean;
}

export interface LevelUp {
  target: Target;
  name: string;
}

function movable(drive: Notebook, ids: string[]) {
  return ids.filter((id) => !isFixedDriveFolder(drive, id));
}

export async function moveAll(
  drive: Notebook,
  ids: string[],
  target: string | null,
) {
  const taken = takenNames(drive, target);

  for (const id of movable(drive, ids)) {
    const page = drive.pages.get(id);
    const item = page && !page.archived ? driveItem(page) : null;

    if (!page || !item || treeParent(drive.pages, page) === target) continue;

    try {
      moveItem(drive, id, target);
    } catch {
      continue;
    }

    const name = movedName(item.name, taken, item.kind === "folder");

    taken.add(nameKey(name));
    if (name !== item.name) await renameItem(drive, id, name);
  }

  await drive.flush();
}

function levelUpOf(drive: Notebook, ids: string[], t: T): LevelUp | null {
  const target = oneLevelUp(drive, movable(drive, ids));

  if (target === undefined) return null;

  return { target, name: folderName(drive, target, t("drive")) };
}

async function trashAll(drive: Notebook, ids: string[]) {
  return removeItems(drive, movable(drive, ids));
}

function trashedNotice(context: ActionContext, step: Step, erased: number) {
  if (!erased) return undoable(context, "driveTrashedToast", step);
  if (step.length) return undoable(context, "driveTrashedErasedToast", step);
  context.announce(counted(context.t, "driveErasedToast", erased));
}

export function useFileOpening(drive: Notebook, guard: Guard) {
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
  const quickLook = async (item: DriveItem) => {
    if (!item.revision) return;
    await drive.flush();
    await command("drive_quick_look", {
      space: drive.id,
      doc: item.id,
      file: item.revision,
      name: item.name,
    });
  };
  const openFile = (item: DriveItem) => {
    const kind = previewKind(item);

    if (kind) return guard(() => preview(item, kind));
    guard(() => (quickLookable(item) ? quickLook(item) : download(item)));
  };
  const openRevision = async (
    item: DriveItem,
    entry: Entry,
    revision: Revision,
  ) => {
    const shownAs = { ...item, type: revision.type, size: revision.size };
    const kind = previewKind(shownAs);

    if (kind) return setShown({ entry, revision, name: item.name, kind });
    if (!quickLookable(shownAs))
      return exportFile(drive, entry, revision.id, item.name);
    await drive.flush();
    await command("drive_quick_look", {
      space: drive.id,
      doc: item.id,
      file: revision.id,
      name: item.name,
    });
  };

  return {
    shown,
    setShown,
    openFile,
    download: (item: DriveItem) => guard(() => download(item)),
    openRevision: (item: DriveItem, entry: Entry, revision: Revision) =>
      guard(() => openRevision(item, entry, revision)),
    saveRevision: (item: DriveItem, entry: Entry, revision: Revision) =>
      guard(() => exportFile(drive, entry, revision.id, item.name)),
  };
}

type BusyWith = (text: string, run: () => Promise<unknown>) => void;

function useBusy(t: T, guard: Guard) {
  const [busy, setBusy] = useState("");
  const busyWith: BusyWith = (text, run) =>
    guard(async () => {
      setBusy(text);

      try {
        await run();
      } catch (error) {
        throw readable(error, t);
      } finally {
        setBusy("");
      }
    });

  return { busy, busyWith };
}

export type Announce = (text: string, undo?: () => void) => void;

export interface ActionContext {
  drive: Notebook;
  folder: string | null;
  mobile?: boolean;
  open: (step: string) => void;
  uploads: Uploads;
  t: T;
  guard: Guard;
  announce: Announce;
}

function counted(t: T, word: Word, count: number) {
  return t(word).replace("{count}", String(count));
}

function offerUndo(context: ActionContext, step: Step, text: string) {
  const { drive, t, guard, announce } = context;

  if (!step.length) return;
  const undo = () =>
    guard(async () => {
      if ((await undoStep(drive, step)) === "changed")
        announce(t("driveUndoChanged"));
    });

  announce(text, undo);
}

function undoable(context: ActionContext, word: Word, step: Step) {
  offerUndo(context, step, counted(context.t, word, step.length));
}

function movedNotice(context: ActionContext, step: Step, target: Target) {
  const { drive, t } = context;
  const place = folderName(drive, target, t("drive"));
  const text = counted(t, "driveMovedToast", step.length);

  offerUndo(
    context,
    step,
    text.replace("{name}", () => place),
  );
}

function folderOf(drive: Notebook, ids: string[]) {
  const page = drive.pages.get(ids[0]);

  return page ? treeParent(drive.pages, page) : null;
}

function useClipboard(context: ActionContext, busyWith: BusyWith) {
  const { drive, mobile, t, guard } = context;
  const copied = [...useCopied(drive.id)];
  const copyInto = (ids: string[], target: string | null) =>
    busyWith(counted(t, "driveCopying", ids.length), async () => {
      const step = await recordedCreationStep(drive, () =>
        copyItems(drive, ids, target, t("driveCopyWord")),
      );

      undoable(context, "driveCopiedToast", step);
    });
  const paste = (target: string | null, moving: boolean) => {
    if (!copied.length) return;
    if (moving || mobile) forgetCopied();
    if (!moving) return copyInto(copied, target);
    guard(async () => {
      const step = await recordedStep(drive, copied, () =>
        moveAll(drive, copied, target),
      );

      movedNotice(context, step, target);
    });
  };

  return {
    copied: copied.length,
    copy: (ids: string[]) => rememberCopied(drive.id, ids),
    stopCopying: forgetCopied,
    duplicate: (ids: string[]) => copyInto(ids, folderOf(drive, ids)),
    paste,
  };
}

export interface Uploads {
  into: (folder: string) => void;
  version: (item: DriveItem) => void;
  dropVersion: (item: DriveItem, file: File) => void;
}

export function useDriveActions(context: ActionContext) {
  const { drive, open, uploads, t, guard } = context;
  const [ask, asking] = useAsk(t);
  const [moving, setMoving] = useState<string[] | null>(null);
  const [versioned, setVersioned] = useState<DriveItem | null>(null);
  const files = useFileOpening(drive, guard);
  const { busy, busyWith } = useBusy(t, guard);
  const clipboard = useClipboard(context, busyWith);
  const { pins, mode } = usePins(drive);
  const actions: DriveActions = {
    open: (item) =>
      item.kind === "folder" ? open(driveStep(item.id)) : files.openFile(item),
    download: files.download,
    rename: (item) =>
      guard(async () => {
        if (isFixedDriveFolder(drive, item.id)) return;
        const name = await ask(t("rename"), item.name);

        if (name?.trim())
          await recorded(drive, [item.id], () =>
            renameItem(drive, item.id, name),
          );
      }),
    trash: (ids) =>
      guard(async () => {
        let erased: string[] = [];
        const step = await recordedStep(drive, ids, async () => {
          erased = await trashAll(drive, ids);
        });

        trashedNotice(context, step, erased.length);
      }),
    move: (ids, target) =>
      guard(async () => {
        const step = await recordedStep(drive, ids, () =>
          moveAll(drive, ids, target),
        );

        movedNotice(context, step, target);
      }),
    moveTo: (ids) => {
      const chosen = movable(drive, ids);

      setMoving(chosen.length ? chosen : null);
    },
    levelUp: (ids) => levelUpOf(drive, ids, t),
    exportFolder: (item) =>
      busyWith(t("driveExporting"), () => exportFolder(drive, item)),
    uploadInto: uploads.into,
    newVersion: (item) => {
      if (item.kind === "file") uploads.version(item);
    },
    versionFrom: (item, file) => {
      if (item.kind === "file") uploads.dropVersion(item, file);
    },
    versions: (item) => {
      if (item.kind === "file") setVersioned(item);
    },
    copyLink: (item) => guard(() => copyDriveLink(item.id, item.name)),
    excludeFromAi: (item) =>
      guard(() =>
        recorded(drive, [item.id], async () => {
          await drive.change(item.id, { aiExcluded: !item.aiExcluded });
          await drive.flush();
        }),
      ),
    pinState: (id) => pinOf(drive.pages, pins, id),
    keepsAll: mode === "all",
    keepOffline: (ids, on) =>
      guard(async () => {
        await keepOffline(drive, ids, on);
        if (on) keepTransferring(bytesBelow(drive, ids), t("driveKeepTitle"));
      }),
    freeUp: (ids) => guard(() => freeUp(drive, ids)),
    fixed: (id) => isFixedDriveFolder(drive, id),
    ...clipboard,
  };

  return {
    actions,
    ask,
    asking,
    busy,
    moving,
    stopMoving: () => setMoving(null),
    versioned,
    stopVersions: () => setVersioned(null),
    openRevision: files.openRevision,
    saveRevision: files.saveRevision,
    shown: files.shown,
    setShown: files.setShown,
  };
}

const GIB = 1024 ** 3;

function readable(error: unknown, t: T) {
  if (String(error).includes(NO_ROOM)) return Error(t("driveNoRoom"));
  if (String(error).includes(TOO_LARGE))
    return Error(
      t("driveTooLarge").replace("{size}", `${MAX_FILE_BYTES / GIB} GiB`),
    );

  return String(error).includes(TOO_MANY)
    ? Error(t("driveTooMany").replace("{count}", String(MAX_IMPORT_FILES)))
    : error;
}

function bytesOf(sizes: number[]) {
  return sizes.reduce((total, size) => total + size, 0);
}

interface Taken {
  sizes: number[];
  missed: number;
}

export function useImport(drive: Notebook, t: T, guard: Guard) {
  const tracked = (work: (handle: ImportHandle) => Promise<Taken>) =>
    guard(async () => {
      const handle = beginImport();

      reportImportProblem("");

      try {
        const { sizes, missed } = await work(handle);

        keepTransferring(bytesOf(sizes), t("driveKeepTitle"));
        if (missed) throw missedPicks(missed, t);
      } catch (error) {
        reportImportProblem(problemText(readable(error, t)));
      } finally {
        handle.end();
      }
    });
  const run = (collect: () => Promise<Incoming[]>, target: string | null) =>
    tracked(async (handle) => {
      const incoming = await collect();

      handle.counted(incoming.length);
      await importInto(drive, incoming, target, handle.left, handle.signal);

      return { sizes: incoming.map(({ file }) => file.size), missed: 0 };
    });
  const native = (source: PickSource, target: string | null) =>
    tracked(async (handle) => {
      const { files, missed } = await pickNative(source);

      handle.counted(files.length);
      await importPicked(drive, files, target, handle.left, handle.signal);

      return { sizes: files.map((item) => item.size), missed };
    });

  return {
    native,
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
