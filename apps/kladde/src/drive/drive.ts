import {
  Notebook,
  mayMove,
  treeParent,
  type Entry,
  type Page,
} from "../notebook/notebook";
import type { SyncChoice } from "../sync/useSyncBooks";
import { importPickedFile, type PickedFile } from "./nativePicking";
import { command, rawCommand } from "../platform/native";
import {
  FILE_ID,
  FILE_PART_BYTES,
  contentHash,
  type StoredParts,
} from "../files/attachments";
import {
  MAX_FILE_BYTES,
  MAX_NAME_CHARS,
  type RevisionMeta,
  fileState,
  recordRevision,
  validType,
} from "./revisions";

export const DRIVE_TITLE = "Drive";
export const FALLBACK_NAME = "Datei";
const HIDDEN = /[\p{Cc}‪-‮⁦-⁩]/gu;
const MAX_TIME_MS = 32_503_680_000_000;
const MAX_TRAIL_DEPTH = 64;

export type ItemKind = "folder" | "file";

export interface DriveItem {
  id: string;
  kind: ItemKind;
  name: string;
  parent: string | null;
  size: number;
  type: string;
  modified: number;
  archived: number | null;
  revision?: string | null;
  aiExcluded?: boolean;
}

export function driveName(raw: string) {
  const cleaned = raw
    .normalize("NFC")
    .replace(HIDDEN, "")
    .replaceAll("/", "-")
    .trim();
  const name = [...cleaned].slice(0, MAX_NAME_CHARS).join("").trim();

  return name || FALLBACK_NAME;
}

function boundedSize(value: unknown) {
  return Number.isSafeInteger(value) &&
    (value as number) >= 0 &&
    (value as number) <= MAX_FILE_BYTES
    ? (value as number)
    : 0;
}

export function boundedTime(value: unknown) {
  return Number.isSafeInteger(value) &&
    (value as number) >= 0 &&
    (value as number) <= MAX_TIME_MS
    ? (value as number)
    : 0;
}

export function driveItem(page: Page): DriveItem | null {
  if (page.kind !== "folder" && page.kind !== "file") return null;

  return {
    id: page.id,
    kind: page.kind,
    name: driveName(String(page.title ?? "")),
    parent: page.parent && FILE_ID.test(page.parent) ? page.parent : null,
    size: page.kind === "file" ? boundedSize(page.size) : 0,
    type: validType(page.type) ? page.type : "",
    modified: boundedTime(page.modified ?? page.updated),
    archived: page.archived,
    revision:
      page.kind === "file" && page.revision && FILE_ID.test(page.revision)
        ? page.revision
        : null,
    aiExcluded: page.aiExcluded === true,
  };
}

interface DriveStatus {
  local: string | null;
  stray: string[];
  off?: boolean;
}

export const DRIVE_OFF = "Drive switched off here";

export async function driveSwitchedOff() {
  const status = await command<DriveStatus>("drive_status");

  return status.off === true;
}

export async function localDriveId() {
  const status = await command<DriveStatus | null>("drive_status");
  const local = status?.local;

  if (status?.off === true || typeof local !== "string") return null;

  return FILE_ID.test(local) ? local : null;
}

interface Adoption {
  drive: string;
  moved: string[];
}

export interface OpenedDrive {
  drive: Notebook;
  adopted: number;
}

function twinKey(name: string) {
  return name.normalize("NFC").toLocaleLowerCase();
}

function topFolders(drive: Notebook) {
  return [...drive.pages.values()].filter(
    (page) => page.kind === "folder" && !page.parent && !page.archived,
  );
}

export async function mergeTwins(drive: Notebook, moved: string[]) {
  const arrived = new Set(moved);
  const folders = topFolders(drive);
  const kept = new Map(
    folders
      .filter((folder) => !arrived.has(folder.id))
      .map((folder) => [twinKey(folder.title), folder.id]),
  );

  for (const folder of folders.filter((folder) => arrived.has(folder.id))) {
    const target = kept.get(twinKey(folder.title));

    if (!target) continue;
    for (const child of [...drive.pages.values()])
      if (child.parent === folder.id) moveItem(drive, child.id, target);
    await drive.trashBranch(folder.id, Date.now());
  }

  await drive.flush();
}

async function adopted(): Promise<Adoption | null> {
  const status = await command<DriveStatus>("drive_status");

  if (status.off === true) throw Error(DRIVE_OFF);
  if (!status.local) return null;
  if (!status.stray.length) return { drive: status.local, moved: [] };

  return command<Adoption | null>("adopt_drives");
}

export async function openDrive(): Promise<OpenedDrive> {
  const adoption = await adopted();

  if (!adoption)
    return { drive: await Notebook.create(DRIVE_TITLE, "drive"), adopted: 0 };
  const drive = await Notebook.open(adoption.drive, "drive");

  if (adoption.moved.length) await mergeTwins(drive, adoption.moved);

  return { drive, adopted: adoption.moved.length };
}

export async function connectDrive(drive: Notebook) {
  const choices = await command<SyncChoice[]>("sync_choices", {
    refresh: true,
  });
  const remote = choices.find(
    (choice) => choice.drive && !choice.local && choice.id !== drive.id,
  );
  const target = remote?.id ?? drive.id;

  await command("exclude_space", { space: target, excluded: false });
  if (!remote) await command("remote_spaces", { link: drive.id });
  await command("sync_now", { space: target });

  return Boolean(remote);
}

export function createFolder(
  drive: Notebook,
  name: string,
  parent: string | null,
) {
  return drive.add(driveName(name), "folder", parent);
}

async function storeDriveParts(drive: Notebook, doc: string, file: Blob) {
  if (file.size > MAX_FILE_BYTES) throw Error("File too large");
  const stored: StoredParts = { parts: [], sha256: [] };
  const headers = { "kladde-space": drive.id, "kladde-doc": doc };

  for (
    let offset = 0;
    offset === 0 || offset < file.size;
    offset += FILE_PART_BYTES
  ) {
    const part = file.slice(offset, offset + FILE_PART_BYTES);
    const bytes = new Uint8Array(await part.arrayBuffer());
    const id = await rawCommand<string>("drive_add_part", bytes, headers);

    if (typeof id !== "string" || !FILE_ID.test(id))
      throw Error("Invalid file");
    stored.parts.push(id);
    stored.sha256.push(await contentHash(part));
  }

  return stored;
}

function describe(file: File): RevisionMeta {
  return {
    name: driveName(file.name),
    type: validType(file.type) ? file.type : "",
    size: file.size,
    modified: boundedTime(file.lastModified),
  };
}

export function listRevision(
  drive: Notebook,
  entry: Entry,
  meta: RevisionMeta,
  revision: string,
) {
  const page = drive.pages.get(entry.id);

  if (!page) throw Error("Document unavailable");
  const { size, type, modified } = meta;

  drive.pages.set(entry.id, {
    ...page,
    size,
    type,
    modified,
    revision,
    updated: Date.now(),
  });
}

async function storeRevision(
  drive: Notebook,
  entry: Entry,
  file: File,
  base: string | null,
) {
  const meta = describe(file);
  const stored = await storeDriveParts(drive, entry.id, file);
  const revision = recordRevision(entry, stored, meta, base);

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();

  return revision;
}

export async function addFile(
  drive: Notebook,
  file: File,
  parent: string | null,
) {
  const entry = drive.add(driveName(file.name), "file", parent);

  await drive.flush();
  await storeRevision(drive, entry, file, null);

  return entry;
}

export async function addPicked(
  drive: Notebook,
  picked: PickedFile,
  parent: string | null,
) {
  const name = driveName(picked.name);
  const entry = drive.add(name, "file", parent);

  await drive.flush();

  try {
    const saved = await importPickedFile(picked.token, drive.id, entry.id);
    const meta: RevisionMeta = {
      name,
      type: validType(picked.type) ? picked.type : "",
      size: saved.size,
      modified: boundedTime(picked.modified),
    };
    const revision = recordRevision(entry, saved, meta, null);

    listRevision(drive, entry, meta, revision.id);
    await drive.flush();
  } catch (error) {
    await drive.trashBranch(entry.id, Date.now());
    throw error;
  }

  return entry;
}

export async function replaceFile(drive: Notebook, id: string, file: File) {
  const entry = await drive.load(id);

  if (entry.kind !== "file") throw Error("Not a file");

  return storeRevision(
    drive,
    entry,
    file,
    fileState(entry).current?.id ?? null,
  );
}

export function moveItem(drive: Notebook, id: string, parent: string | null) {
  const page = drive.pages.get(id);
  const target = parent ? drive.pages.get(parent) : null;

  if (
    !page ||
    (parent && target?.kind !== "folder") ||
    !mayMove(drive.pages, id, parent)
  )
    throw Error("Invalid parent");
  drive.pages.set(id, { ...page, parent, updated: Date.now() });
}

export async function renameItem(drive: Notebook, id: string, name: string) {
  await drive.change(id, { title: driveName(name) });
}

export function childPages(drive: Notebook, parent: string | null) {
  return [...drive.pages.values()].filter(
    (page) => !page.archived && treeParent(drive.pages, page) === parent,
  );
}

export type ChildIndex = Map<string | null, Page[]>;

export function childIndex(drive: Notebook): ChildIndex {
  const index: ChildIndex = new Map();

  for (const page of drive.pages.values()) {
    if (page.archived) continue;
    const parent = treeParent(drive.pages, page);
    const siblings = index.get(parent);

    if (siblings) siblings.push(page);
    else index.set(parent, [page]);
  }

  return index;
}

export function folderTrail(drive: Notebook, folder: string | null) {
  const trail: Page[] = [];
  let step = folder ? drive.pages.get(folder) : undefined;

  while (step && trail.length < MAX_TRAIL_DEPTH) {
    trail.unshift(step);
    const parent = treeParent(drive.pages, step);

    step = parent ? drive.pages.get(parent) : undefined;
  }

  return trail;
}

export function drivePlace(
  drive: Notebook,
  parent: string | null,
  root: string,
) {
  const trail = folderTrail(drive, parent).flatMap(
    (page) => driveItem(page)?.name ?? [],
  );

  return [root, ...trail].join(" / ");
}

export function isInTrash(drive: Notebook, item: DriveItem) {
  return (
    Boolean(item.archived) ||
    folderTrail(drive, item.parent).some((page) => Boolean(page.archived))
  );
}
