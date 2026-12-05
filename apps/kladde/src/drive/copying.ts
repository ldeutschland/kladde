import {
  mayMove,
  treeParent,
  type Notebook,
  type Page,
} from "../notebook/notebook";
import { command } from "../platform/native";
import { FILE_ID } from "../files/attachments";
import {
  FALLBACK_NAME,
  childPages,
  driveItem,
  driveName,
  listRevision,
} from "./drive";
import { MAX_IMPORT_DEPTH, MAX_IMPORT_FILES, TOO_MANY } from "./importing";
import { fileState, recordRevision } from "./revisions";

const MAX_NUMBERED = 99;

type ChildIndex = Map<string | null, Page[]>;

function nameKey(name: string) {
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

export function copyName(
  name: string,
  taken: ReadonlySet<string>,
  word: string,
  folder: boolean,
) {
  if (!taken.has(nameKey(name))) return name;
  const [stem, extension] = split(name, folder);

  for (let count = 1; count <= MAX_NUMBERED; count++) {
    const numbered = count > 1 ? " " + count : "";
    const candidate = driveName(stem + " " + word + numbered + extension);

    if (!taken.has(nameKey(candidate))) return candidate;
  }

  return driveName(stem + " " + word + " " + crypto.randomUUID() + extension);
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

async function copyFile(
  drive: Notebook,
  page: Page,
  parent: string | null,
  name: string,
) {
  const revision = fileState(await drive.load(page.id)).current;

  if (!revision) throw Error("File unavailable");
  const entry = drive.add(name, "file", parent);

  await drive.flush();

  try {
    const parts = await copiedParts(drive, page.id, entry.id, revision.parts);
    const { type, size, modified } = revision;
    const meta = { name, type, size, modified };
    const copy = recordRevision(
      entry,
      { parts, sha256: revision.sha256 },
      meta,
      null,
    );

    listRevision(drive, entry, meta, copy.id);
    await drive.flush();
  } catch (error) {
    await drive.trashBranch(entry.id, Date.now());
    throw error;
  }
}

function childIndex(drive: Notebook): ChildIndex {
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
) {
  if (page.kind === "file") return copyFile(drive, page, parent, name);
  const folder = drive.add(name, "folder", parent);

  for (const child of index.get(page.id) ?? []) {
    const childName = driveItem(child)?.name ?? FALLBACK_NAME;

    await copyBranch(drive, index, child, folder.id, childName);
  }
}

function copyable(drive: Notebook, ids: string[], target: string | null) {
  return ids.flatMap((id) => {
    const page = drive.pages.get(id);
    const item = page && !page.archived ? driveItem(page) : null;

    if (!page || !item) return [];
    if (item.kind === "folder" && !mayMove(drive.pages, id, target)) return [];

    return [{ page, item }];
  });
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

  for (const { page, item } of chosen) {
    const name = copyName(item.name, taken, word, item.kind === "folder");

    taken.add(nameKey(name));
    await copyBranch(drive, index, page, target, name);
  }

  await drive.flush();
}
