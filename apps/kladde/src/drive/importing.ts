import type { Notebook } from "../notebook/notebook";
import { addFile, addPicked, createFolder } from "./drive";
import { removedMeanwhile, wasRemovedMeanwhile } from "./removedMeanwhile";
import { eachAtOnce } from "./atOnce";
import { discardPicked, type PickedFile } from "./nativePicking";

export const MAX_IMPORT_FILES = 10_000;
export const MAX_IMPORT_DEPTH = 32;
const FILES_AT_ONCE = 3;
const JUNK = /^(\.DS_Store|Thumbs\.db|desktop\.ini|\._.*)$/i;

export const TOO_MANY = "Too many files";

export interface Incoming {
  folders: string[];
  file: File;
}

function checked(found: Incoming[], depth: number) {
  if (found.length >= MAX_IMPORT_FILES || depth > MAX_IMPORT_DEPTH)
    throw Error(TOO_MANY);
}

export function isJunk(name: string) {
  return JUNK.test(name);
}

export function pickedFiles(files: File[]): Incoming[] {
  if (files.length > MAX_IMPORT_FILES) throw Error(TOO_MANY);

  return files
    .map((file) => {
      const relative = (file as File & { webkitRelativePath?: string })
        .webkitRelativePath;
      const parts = (relative || file.name).split("/").filter(Boolean);

      if (parts.length - 1 > MAX_IMPORT_DEPTH) throw Error(TOO_MANY);

      return { folders: parts.slice(0, -1), file };
    })
    .filter(({ file, folders }) => !isJunk(file.name) && !folders.some(isJunk));
}

function fileOf(entry: FileSystemFileEntry) {
  return new Promise<File>((done, fail) => entry.file(done, fail));
}

async function entriesIn(directory: FileSystemDirectoryEntry) {
  const reader = directory.createReader();
  const all: FileSystemEntry[] = [];

  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((done, fail) =>
      reader.readEntries(done, fail),
    );

    if (!batch.length) return all;
    all.push(...batch);
    if (all.length > MAX_IMPORT_FILES) throw Error(TOO_MANY);
  }
}

async function walk(
  entry: FileSystemEntry,
  folders: string[],
  found: Incoming[],
) {
  checked(found, folders.length);
  if (isJunk(entry.name)) return;

  if (entry.isFile) {
    found.push({ folders, file: await fileOf(entry as FileSystemFileEntry) });

    return;
  }

  if (!entry.isDirectory) return;
  const inside = [...folders, entry.name];

  for (const child of await entriesIn(entry as FileSystemDirectoryEntry))
    await walk(child, inside, found);
}

export function droppedEntries(transfer: DataTransfer) {
  return Array.from(transfer.items)
    .map((item) => item.webkitGetAsEntry?.() ?? null)
    .filter((entry): entry is FileSystemEntry => entry !== null);
}

export async function gathered(entries: FileSystemEntry[]) {
  const found: Incoming[] = [];

  for (const entry of entries) await walk(entry, [], found);

  return found;
}

function livePlace(drive: Notebook, folder: string | null) {
  if (!folder) return null;
  const page = drive.pages.get(folder);

  if (!page || page.archived) throw removedMeanwhile();

  return folder;
}

function folderFor(
  drive: Notebook,
  made: Map<string, string>,
  folders: string[],
  parent: string | null,
) {
  let current = parent;

  for (const [depth, name] of folders.entries()) {
    const key = folders.slice(0, depth + 1).join("/");
    const known = made.get(key);

    current = known ?? createFolder(drive, name, livePlace(drive, current)).id;
    made.set(key, current);
  }

  return livePlace(drive, current);
}

async function addedUnlessRemoved(add: () => Promise<unknown>) {
  try {
    await add();

    return true;
  } catch (error) {
    if (!wasRemovedMeanwhile(error)) throw error;

    return false;
  }
}

export async function importInto(
  drive: Notebook,
  incoming: Incoming[],
  parent: string | null,
  left: (count: number) => void,
  signal?: AbortSignal,
) {
  const made = new Map<string, string>();

  await eachAtOnce(
    incoming,
    FILES_AT_ONCE,
    async (item, index) => {
      left(incoming.length - index);
      await addedUnlessRemoved(async () =>
        addFile(drive, item.file, folderFor(drive, made, item.folders, parent)),
      );
    },
    signal,
  );
}

export async function importPicked(
  drive: Notebook,
  picked: PickedFile[],
  parent: string | null,
  left: (count: number) => void,
  signal?: AbortSignal,
) {
  const made = new Map<string, string>();
  const added = new Set<string>();

  try {
    await eachAtOnce(
      picked,
      FILES_AT_ONCE,
      async (item, index) => {
        left(picked.length - index);
        const isAdded = await addedUnlessRemoved(async () =>
          addPicked(drive, item, folderFor(drive, made, item.folders, parent)),
        );

        if (isAdded) added.add(item.token);
      },
      signal,
    );
  } finally {
    const unused = picked.filter((item) => !added.has(item.token));

    await discardPicked(unused.map((item) => item.token)).catch(
      () => undefined,
    );
  }
}
