import type { Notebook } from "../notebook/notebook";
import { FILE_ID } from "../files/attachments";
import {
  NO_ROOM,
  TOO_LARGE,
  TOO_MANY_VERSIONS,
  addPicked,
  addPickedVersion,
  createFolder,
  eraseItems,
  moveItem,
  renameItem,
} from "./drive";
import { isFixedDriveFolder } from "./fixedDriveFolders";
import { removeItems } from "./removing";
import { restorePage } from "../workspace/commands";
import { checkedPicked, type PickedFile } from "./nativePicking";

export const NOT_FOUND = "notFound";
export const INVALID = "invalid";
export const NOT_READY = "notReady";
const FAILED = "failed";
const KNOWN_ERRORS = new Map([
  [NOT_FOUND, NOT_FOUND],
  [INVALID, INVALID],
  [NOT_READY, NOT_READY],
  [TOO_LARGE, "tooLarge"],
  [TOO_MANY_VERSIONS, "tooLarge"],
  [NO_ROOM, "noRoom"],
]);

export type FinderChange =
  | { action: "createFolder"; parent: string | null; name: string }
  | { action: "createFile"; parent: string | null; picked: PickedFile }
  | {
      action: "update";
      id: string;
      name: string | null;
      moved: boolean;
      parent: string | null;
      picked: PickedFile | null;
      base?: string | null;
    }
  | { action: "trash"; id: string }
  | {
      action: "restore";
      id: string;
      parent: string | null;
      name: string | null;
    }
  | { action: "erase"; id: string };

export type FinderRequest = FinderChange & { request: number };

function place(value: unknown) {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string" || !FILE_ID.test(value)) throw Error(INVALID);

  return value;
}

function itemId(value: unknown) {
  const id = place(value);

  if (!id) throw Error(INVALID);

  return id;
}

function text(value: unknown) {
  if (typeof value !== "string" || !value.trim()) throw Error(INVALID);

  return value;
}

function pickedFile(value: unknown) {
  const [picked] = checkedPicked([value]);

  if (!picked) throw Error(INVALID);

  return picked;
}

function checkedUpdate(raw: Record<string, unknown>): FinderChange {
  return {
    action: "update",
    id: itemId(raw.id),
    name: raw.name == null ? null : text(raw.name),
    moved: raw.moved === true,
    parent: place(raw.parent),
    picked: raw.picked == null ? null : pickedFile(raw.picked),
    base: place(raw.base),
  };
}

function checkedChange(raw: Record<string, unknown>): FinderChange {
  switch (raw.action) {
    case "createFolder":
      return {
        action: "createFolder",
        parent: place(raw.parent),
        name: text(raw.name),
      };
    case "createFile":
      return {
        action: "createFile",
        parent: place(raw.parent),
        picked: pickedFile(raw.picked),
      };
    case "update":
      return checkedUpdate(raw);
    case "trash":
      return { action: "trash", id: itemId(raw.id) };
    case "restore":
      return {
        action: "restore",
        id: itemId(raw.id),
        parent: place(raw.parent),
        name: raw.name == null ? null : text(raw.name),
      };
    case "erase":
      return { action: "erase", id: itemId(raw.id) };
    default:
      throw Error(INVALID);
  }
}

export function checkedRequest(value: unknown): FinderRequest | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;

  if (!Number.isSafeInteger(raw.request)) return null;

  try {
    return { ...checkedChange(raw), request: raw.request as number };
  } catch {
    return null;
  }
}

function liveFolder(drive: Notebook, parent: string | null) {
  if (!parent) return null;
  const page = drive.pages.get(parent);

  if (!page || page.archived || page.kind !== "folder") throw Error(NOT_FOUND);

  return parent;
}

function liveItem(drive: Notebook, id: string) {
  const page = drive.pages.get(id);
  const listed = page?.kind === "folder" || page?.kind === "file";

  if (!page || page.archived || !listed) throw Error(NOT_FOUND);

  return page;
}

function changeable(drive: Notebook, id: string) {
  const page = liveItem(drive, id);

  if (isFixedDriveFolder(drive, id)) throw Error(INVALID);

  return page;
}

async function editedFile(drive: Notebook, id: string) {
  const page = drive.pages.get(id);

  if (page && page.kind !== "file") throw Error(INVALID);
  if (page?.archived) await restorePage(drive, id);
}

async function updated(
  drive: Notebook,
  change: Extract<FinderChange, { action: "update" }>,
) {
  if (change.picked) await editedFile(drive, change.id);
  liveItem(drive, change.id);
  if (change.name !== null || change.moved) changeable(drive, change.id);
  if (change.moved)
    moveItem(drive, change.id, liveFolder(drive, change.parent));
  if (change.name !== null) await renameItem(drive, change.id, change.name);
  await drive.flush();
  if (change.picked)
    await addPickedVersion(drive, change.id, change.picked, change.base);

  return change.id;
}

async function trashed(drive: Notebook, id: string) {
  const page = drive.pages.get(id);

  if (!page || page.archived) return id;
  changeable(drive, id);
  await removeItems(drive, [id]);

  return id;
}

function trashedItem(drive: Notebook, id: string) {
  const page = drive.pages.get(id);
  const listed = page?.kind === "folder" || page?.kind === "file";

  if (!page || !page.archived || !listed) throw Error(NOT_FOUND);

  return page;
}

async function restored(
  drive: Notebook,
  change: Extract<FinderChange, { action: "restore" }>,
) {
  const parent = liveFolder(drive, change.parent);

  trashedItem(drive, change.id);
  await restorePage(drive, change.id);
  if (drive.pages.get(change.id)?.parent !== parent)
    moveItem(drive, change.id, parent);
  if (change.name !== null) await renameItem(drive, change.id, change.name);
  await drive.flush();

  return change.id;
}

function trashedChildren(drive: Notebook) {
  const children = new Map<string, string[]>();

  for (const page of drive.pages.values()) {
    if (!page.archived || !page.parent) continue;
    const known = children.get(page.parent) ?? [];

    known.push(page.id);
    children.set(page.parent, known);
  }

  return children;
}

function trashedBelow(drive: Notebook, root: string) {
  const children = trashedChildren(drive);
  const found = new Set([root]);

  for (const id of found)
    for (const child of children.get(id) ?? []) found.add(child);

  return [...found];
}

async function erased(drive: Notebook, id: string) {
  if (!drive.pages.get(id)) return id;
  trashedItem(drive, id);
  await eraseItems(drive, trashedBelow(drive, id));

  return id;
}

async function applied(drive: Notebook, change: FinderChange) {
  switch (change.action) {
    case "createFolder": {
      const parent = liveFolder(drive, change.parent);
      const entry = createFolder(drive, change.name, parent);

      await drive.flush();

      return entry.id;
    }
    case "createFile": {
      const parent = liveFolder(drive, change.parent);

      return (await addPicked(drive, change.picked, parent)).id;
    }
    case "update":
      return updated(drive, change);
    case "trash":
      return trashed(drive, change.id);
    case "restore":
      return restored(drive, change);
    case "erase":
      return erased(drive, change.id);
  }
}

export async function applyFinderChange(drive: Notebook, change: FinderChange) {
  await drive.pages.whole();

  return applied(drive, change);
}

export function finderError(problem: unknown) {
  const message = problem instanceof Error ? problem.message : String(problem);

  for (const [known, code] of KNOWN_ERRORS)
    if (message.includes(known)) return code;

  return FAILED;
}
