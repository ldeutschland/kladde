import {
  Notebook,
  mayMove,
  treeParent,
  type Entry,
  type Page,
} from "../notebook/notebook";
import type { SyncChoice } from "../sync/useSyncBooks";
import { applyRemote } from "../sync/sync";
import {
  discardPicked,
  importPickedFile,
  type PickedFile,
} from "./nativePicking";
import { deviceKind } from "./deviceKind";
import { whileAdding } from "./adding";
import { eachAtOnce } from "./atOnce";
import { command, rawCommand } from "../platform/native";
import {
  FILE_ID,
  FILE_PART_BYTES,
  bytesHash,
  type StoredParts,
} from "../files/attachments";
import {
  MAX_FILE_BYTES,
  MAX_NAME_CHARS,
  type Revision,
  type RevisionMeta,
  fileState,
  hasRoom,
  hasRoomToKeep,
  partCount,
  recordRevision,
  validType,
} from "./revisions";
import { shortenedName } from "../files/download";
import { removedMeanwhile } from "./removedMeanwhile";
import type { EditedFile } from "../viewer/viewing";

export const DRIVE_TITLE = "Drive";
export const FALLBACK_NAME = "Datei";
const HIDDEN = /[\p{Cc}‪-‮⁦-⁩]/gu;
const MAX_TIME_MS = 32_503_680_000_000;
const MAX_TRAIL_DEPTH = 64;
const PARTS_AT_ONCE = 2;

export const TOO_LARGE = "File too large";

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

  return shortenedName(cleaned, MAX_NAME_CHARS) || FALLBACK_NAME;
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
export const TOO_MANY_VERSIONS = "Too many versions";
export const NO_ROOM = "Not enough space on this device";
export const ACCOUNT_DRIVE_UNKNOWN = "Could not check the account's Drive";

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

function unknownKind(choice: SyncChoice) {
  return !choice.local && choice.title === null;
}

export async function connectDrive(drive: Notebook) {
  const choices = await command<SyncChoice[]>("sync_choices", {
    refresh: true,
  });
  const account = choices.find(
    (choice) => choice.drive && choice.id !== drive.id,
  );

  if (!account && choices.some(unknownKind)) throw Error(ACCOUNT_DRIVE_UNKNOWN);
  const target = account?.id ?? drive.id;

  await command("exclude_space", { space: target, excluded: false });
  if (!account) await command("remote_spaces", { link: drive.id });
  await command("sync_now", { space: target });

  return Boolean(account);
}

export async function eraseItems(drive: Notebook, ids: string[]) {
  const trashed = [...new Set(ids)].filter(
    (id) => drive.pages.get(id)?.archived,
  );

  if (trashed.length) await drive.eraseMany(trashed);
}

async function discardItem(drive: Notebook, id: string) {
  await drive.trashBranch(id, Date.now());
  await eraseItems(drive, drive.branch(id));
}

export function createFolder(
  drive: Notebook,
  name: string,
  parent: string | null,
) {
  return drive.add(driveName(name), "folder", parent);
}

interface PartSlot {
  drive: Notebook;
  doc: string;
  base: Revision | null;
  index: number;
}

async function reusedPart(slot: PartSlot, hash: string) {
  const { drive, doc, base, index } = slot;
  const part = base?.parts[index];

  if (!part || base?.sha256[index] !== hash) return null;
  const reused = await command<unknown>("drive_reuse_part", {
    space: drive.id,
    doc,
    part,
    sha256: hash,
  }).catch(() => false);

  return reused === true ? part : null;
}

async function uploadedPart(slot: PartSlot, bytes: Uint8Array) {
  const headers = { "kladde-space": slot.drive.id, "kladde-doc": slot.doc };
  const id = await rawCommand<string>("drive_add_part", bytes, headers);

  if (typeof id !== "string" || !FILE_ID.test(id)) throw Error("Invalid file");

  return id;
}

async function storedPart(slot: PartSlot, part: Blob) {
  const bytes = new Uint8Array(await part.arrayBuffer());
  const hash = await bytesHash(bytes);
  const id =
    (await reusedPart(slot, hash)) ?? (await uploadedPart(slot, bytes));

  return { id, hash };
}

async function storeDriveParts(
  drive: Notebook,
  doc: string,
  file: Blob,
  base: Revision | null,
) {
  if (file.size > MAX_FILE_BYTES) throw Error(TOO_LARGE);
  const count = Math.max(1, Math.ceil(file.size / FILE_PART_BYTES));
  const indexes = Array.from({ length: count }, (_, index) => index);
  const stored: StoredParts = { parts: [], sha256: [] };

  await eachAtOnce(indexes, PARTS_AT_ONCE, async (index) => {
    const offset = index * FILE_PART_BYTES;
    const part = file.slice(offset, offset + FILE_PART_BYTES);
    const { id, hash } = await storedPart({ drive, doc, base, index }, part);

    stored.parts[index] = id;
    stored.sha256[index] = hash;
  });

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
  meta: RevisionMeta,
  file: File,
  base: Revision | null,
) {
  const stored = await storeDriveParts(drive, entry.id, file, base);
  const by = await deviceKind();
  const revision = recordRevision(entry, stored, meta, base?.id ?? null, by);

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();

  return revision;
}

async function abandoned(drive: Notebook, id: string, error: unknown) {
  if (!drive.pages.has(id)) return removedMeanwhile();
  await discardItem(drive, id).catch(() => undefined);

  return error;
}

async function filled(
  drive: Notebook,
  entry: Entry,
  fill: () => Promise<unknown>,
) {
  await drive.flush();

  try {
    await fill();
  } catch (error) {
    throw await abandoned(drive, entry.id, error);
  }

  return entry;
}

export async function addFile(
  drive: Notebook,
  file: File,
  parent: string | null,
) {
  if (file.size > MAX_FILE_BYTES) throw Error(TOO_LARGE);
  const entry = drive.add(driveName(file.name), "file", parent);
  const store = () => storeRevision(drive, entry, describe(file), file, null);

  return whileAdding(entry.id, () => filled(drive, entry, store));
}

async function storePicked(
  drive: Notebook,
  entry: Entry,
  picked: PickedFile,
  name: string,
) {
  const saved = await importPickedFile(picked.token, drive.id, entry.id);
  const meta: RevisionMeta = {
    name,
    type: validType(picked.type) ? picked.type : "",
    size: saved.size,
    modified: boundedTime(picked.modified),
  };
  const by = await deviceKind();
  const revision = recordRevision(entry, saved, meta, null, by);

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();
}

export async function addPicked(
  drive: Notebook,
  picked: PickedFile,
  parent: string | null,
) {
  const name = driveName(picked.name);
  const entry = drive.add(name, "file", parent);
  const store = () => storePicked(drive, entry, picked, name);

  return whileAdding(entry.id, () => filled(drive, entry, store));
}

async function fileEntry(drive: Notebook, id: string) {
  const entry = await drive.load(id);

  if (entry.kind !== "file") throw Error("Not a file");

  return entry;
}

async function roomFor(drive: Notebook, entry: Entry, size: number) {
  const parts = partCount(size);

  await drive.flush();
  const fits = await command<unknown>("drive_prune_file", {
    space: drive.id,
    doc: entry.id,
    parts,
  });

  await applyRemote(drive, entry.id);
  const state = fileState(entry);

  if (fits === false || !hasRoom(state, parts)) throw Error(TOO_MANY_VERSIONS);

  return state.current;
}

async function roomToKeep(drive: Notebook, entry: Entry) {
  await drive.flush();
  await command<unknown>("drive_prune_file", {
    space: drive.id,
    doc: entry.id,
    parts: 1,
  });
  await applyRemote(drive, entry.id);

  if (!hasRoomToKeep(fileState(entry))) throw Error(TOO_MANY_VERSIONS);
}

function versionMeta(drive: Notebook, entry: Entry, meta: RevisionMeta) {
  const title = drive.pages.get(entry.id)?.title ?? meta.name;

  return { ...meta, name: driveName(title) };
}

export async function addVersion(drive: Notebook, id: string, file: File) {
  const entry = await fileEntry(drive, id);
  const base = await roomFor(drive, entry, file.size);
  const meta = versionMeta(drive, entry, describe(file));

  return storeRevision(drive, entry, meta, file, base);
}

export async function editedVersion(
  drive: Notebook,
  id: string,
  edited: Revision,
  file: EditedFile,
) {
  const entry = await fileEntry(drive, id);

  await roomFor(drive, entry, file.size);
  const meta = versionMeta(drive, entry, {
    name: edited.name,
    type: edited.type,
    size: file.size,
    modified: Date.now(),
  });
  const by = await deviceKind();
  const revision = recordRevision(entry, file.stored, meta, edited.id, by);

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();

  return revision;
}

export function replaceFile(drive: Notebook, id: string, file: File) {
  return addVersion(drive, id, file);
}

function seenOrCurrent(entry: Entry, seen: string | null) {
  const { revisions, current } = fileState(entry);

  return revisions.find((revision) => revision.id === seen) ?? current;
}

async function pickedVersion(
  drive: Notebook,
  entry: Entry,
  picked: PickedFile,
  seen: string | null,
) {
  await roomFor(drive, entry, picked.size);
  const base = seenOrCurrent(entry, seen);
  const saved = await importPickedFile(
    picked.token,
    drive.id,
    entry.id,
    base?.id ?? null,
  );
  const meta = versionMeta(drive, entry, {
    name: picked.name,
    type: validType(picked.type) ? picked.type : "",
    size: saved.size,
    modified: boundedTime(picked.modified),
  });
  const revision = recordRevision(
    entry,
    saved,
    meta,
    base?.id ?? null,
    await deviceKind(),
  );

  listRevision(drive, entry, meta, revision.id);
  await drive.flush();

  return revision;
}

export async function restoredVersion(
  drive: Notebook,
  id: string,
  revision: Revision,
) {
  const entry = await fileEntry(drive, id);
  const base = await roomFor(drive, entry, revision.size);
  const meta = versionMeta(drive, entry, {
    name: revision.name,
    type: revision.type,
    size: revision.size,
    modified: revision.modified,
  });
  const stored = { parts: revision.parts, sha256: revision.sha256 };
  const by = await deviceKind();
  const restored = recordRevision(entry, stored, meta, base?.id ?? null, by);

  listRevision(drive, entry, meta, restored.id);
  await drive.flush();

  return restored;
}

function dropOthers(entry: Entry, heads: string[], kept: string) {
  const files = entry.doc.getMap<Record<string, unknown>>("files");

  for (const id of heads.filter((head) => head !== kept)) {
    const listed = files.get(id);

    if (listed) files.set(id, { ...listed, dropped: true });
  }
}

export async function keepVersion(
  drive: Notebook,
  id: string,
  chosen: Revision,
  seen?: string[],
) {
  const entry = await fileEntry(drive, id);
  const shown = seen ?? fileState(entry).heads;

  await roomToKeep(drive, entry);
  const { heads } = fileState(entry);

  if (heads.length < 2 || !heads.includes(chosen.id)) return null;
  const { name, type, size, modified } = chosen;
  const meta = versionMeta(drive, entry, { name, type, size, modified });
  const stored = { parts: chosen.parts, sha256: chosen.sha256 };
  const kept = recordRevision(
    entry,
    stored,
    meta,
    chosen.id,
    await deviceKind(),
  );

  dropOthers(
    entry,
    heads.filter((head) => shown.includes(head)),
    chosen.id,
  );
  listRevision(drive, entry, meta, kept.id);
  await drive.flush();

  return kept;
}

export async function addPickedVersion(
  drive: Notebook,
  id: string,
  picked: PickedFile,
  seen: string | null = null,
) {
  try {
    const entry = await fileEntry(drive, id);

    return await pickedVersion(drive, entry, picked, seen);
  } catch (error) {
    await discardPicked([picked.token]).catch(() => undefined);
    throw error;
  }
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

export function folderName(
  drive: Notebook,
  folder: string | null,
  root: string,
) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return (page && driveItem(page)?.name) || root;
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
