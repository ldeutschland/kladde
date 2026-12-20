import {
  mayMove,
  type Entry,
  type Notebook,
  type Page,
} from "../notebook/notebook";
import { command } from "../platform/native";
import { FILE_ID } from "../files/attachments";
import {
  FALLBACK_NAME,
  childIndex,
  childPages,
  driveItem,
  driveName,
  listRevision,
  type ChildIndex,
} from "./drive";
import { MAX_IMPORT_DEPTH, MAX_IMPORT_FILES, TOO_MANY } from "./importing";
import { fileState, recordRevision, type Revision } from "./revisions";
import { deviceKind } from "./deviceKind";

const MAX_NUMBERED = 99;

export function nameKey(name: string) {
  return name.normalize("NFC").toLocaleLowerCase();
}

export function takenNames(drive: Notebook, parent: string | null) {
  return new Set(
    childPages(drive, parent).map((page) =>
      nameKey(driveItem(page)?.name ?? ""),
    ),
  );
}

function split(name: string, folder: boolean) {
  const dot = name.lastIndexOf(".");

  return folder || dot <= 0
    ? [name, ""]
    : [name.slice(0, dot), name.slice(dot)];
}

function freeName(
  name: string,
  taken: ReadonlySet<string>,
  folder: boolean,
  suffix: (count: number) => string,
) {
  if (!taken.has(nameKey(name))) return name;
  const [stem, extension] = split(name, folder);

  for (let count = 1; count <= MAX_NUMBERED; count++) {
    const candidate = driveName(stem + suffix(count) + extension);

    if (!taken.has(nameKey(candidate))) return candidate;
  }

  return driveName(stem + suffix(1) + " " + crypto.randomUUID() + extension);
}

export function copyName(
  name: string,
  taken: ReadonlySet<string>,
  word: string,
  folder: boolean,
) {
  return freeName(
    name,
    taken,
    folder,
    (count) => " " + word + (count > 1 ? " " + count : ""),
  );
}

export function movedName(
  name: string,
  taken: ReadonlySet<string>,
  folder: boolean,
) {
  return freeName(name, taken, folder, (count) => " " + (count + 1));
}

async function copiedParts(
  drive: Notebook,
  from: string,
  to: string,
  parts: string[],
) {
  const copied: string[] = [];

  for (const part of parts) {
    const args = { space: drive.id, from, to, part };
    const id = await command<unknown>("drive_copy_part", args);

    if (typeof id !== "string" || !FILE_ID.test(id))
      throw Error("Invalid file");
    copied.push(id);
  }

  return copied;
}

export async function copyRevision(
  drive: Notebook,
  from: string,
  revision: Revision,
  parent: string | null,
  name: string,
) {
  const entry = drive.add(name, "file", parent);

  await drive.flush();

  try {
    const parts = await copiedParts(drive, from, entry.id, revision.parts);
    const { type, size, modified } = revision;
    const meta = { name, type, size, modified };
    const stored = { parts, sha256: revision.sha256 };
    const copy = recordRevision(entry, stored, meta, null, await deviceKind());

    listRevision(drive, entry, meta, copy.id);
    await drive.flush();
  } catch (error) {
    await drive.trashBranch(entry.id, Date.now());
    throw error;
  }

  return entry;
}

async function copyFile(
  drive: Notebook,
  page: Page,
  parent: string | null,
  name: string,
) {
  const revision = fileState(await drive.load(page.id)).current;

  if (!revision) throw Error("File unavailable");

  return copyRevision(drive, page.id, revision, parent, name);
}

function checkSize(index: ChildIndex, ids: string[]) {
  let left = MAX_IMPORT_FILES;
  const walk = (id: string, depth: number) => {
    left -= 1;
    if (depth > MAX_IMPORT_DEPTH || left < 0) throw Error(TOO_MANY);
    for (const child of index.get(id) ?? []) walk(child.id, depth + 1);
  };

  for (const id of ids) walk(id, 0);
}

async function copyBranch(
  drive: Notebook,
  index: ChildIndex,
  page: Page,
  parent: string | null,
  name: string,
): Promise<Entry> {
  if (page.kind === "file") return copyFile(drive, page, parent, name);
  const folder = drive.add(name, "folder", parent);

  try {
    for (const child of index.get(page.id) ?? []) {
      const childName = driveItem(child)?.name ?? FALLBACK_NAME;

      await copyBranch(drive, index, child, folder.id, childName);
    }
  } catch (error) {
    await drive.trashBranch(folder.id, Date.now());
    throw error;
  }

  return folder;
}

function liveItem(drive: Notebook, id: string) {
  const page = drive.pages.get(id);
  const item = page && !page.archived ? driveItem(page) : null;

  return page && item ? [{ page, item }] : [];
}

function copyable(
  drive: Notebook,
  ids: readonly string[],
  target: string | null,
) {
  return ids.flatMap((id) =>
    liveItem(drive, id).filter(
      ({ item }) => item.kind !== "folder" || mayMove(drive.pages, id, target),
    ),
  );
}

export function copiedItems(drive: Notebook, ids: readonly string[]) {
  return ids.flatMap((id) => liveItem(drive, id).map(({ item }) => item));
}

export function canPaste(
  drive: Notebook,
  ids: readonly string[],
  target: string | null,
) {
  return copyable(drive, ids, target).length > 0;
}

export async function copyItems(
  drive: Notebook,
  ids: string[],
  target: string | null,
  word: string,
) {
  const chosen = copyable(drive, ids, target);
  const index = childIndex(drive);
  const taken = takenNames(drive, target);

  checkSize(
    index,
    chosen.map(({ page }) => page.id),
  );

  const copies: Entry[] = [];

  try {
    for (const { page, item } of chosen) {
      const name = copyName(item.name, taken, word, item.kind === "folder");

      taken.add(nameKey(name));
      copies.push(await copyBranch(drive, index, page, target, name));
    }
  } catch (error) {
    for (const copy of copies) await drive.trashBranch(copy.id, Date.now());
    throw error;
  }

  await drive.flush();

  return copies;
}
