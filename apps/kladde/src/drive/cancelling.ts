import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { eachAtOnce } from "./atOnce";
import { driveItem, eraseItems, type DriveItem } from "./drive";
import { stopImports, whenImportsEnd } from "./importProgress";
import { unfinishedFiles, unfinishedNewFiles } from "./removing";
import { fileState } from "./revisions";

const LOADS_AT_ONCE = 8;

export interface Cancelled {
  erased: number;
  paused: number;
  downloads: number;
}

interface Unsent {
  fresh: string[];
  updated: string[];
}

function liveFiles(drive: Notebook) {
  return [...drive.pages.values()].flatMap((page) => {
    const item = page.archived ? null : driveItem(page);

    return item?.kind === "file" ? [item] : [];
  });
}

async function hasEarlierVersions(drive: Notebook, item: DriveItem) {
  if (!item.revision) return false;
  const entry = await drive.load(item.id);

  return fileState(entry).revisions.length > 1;
}

export async function unsentFiles(drive: Notebook): Promise<Unsent> {
  await drive.pages.whole();
  const files = liveFiles(drive);
  const unfinished = new Set(await unfinishedFiles(drive, files));
  const unsent = files.filter((item) => unfinished.has(item.id));
  const unsentNew = new Set(await unfinishedNewFiles(drive, unsent));
  const updated = new Set<string>();

  await eachAtOnce(unsent, LOADS_AT_ONCE, async (item) => {
    if (!unsentNew.has(item.id) || (await hasEarlierVersions(drive, item)))
      updated.add(item.id);
  });

  return {
    fresh: unsent.filter((item) => !updated.has(item.id)).map(({ id }) => id),
    updated: [...updated],
  };
}

async function eraseFresh(drive: Notebook, ids: string[]) {
  if (!ids.length) return;
  const now = Date.now();
  const pages = ids.flatMap((id) => drive.pages.get(id) ?? []);

  drive.pages.setAll(
    pages.map((page) => ({ ...page, archived: now, updated: now })),
  );
  await drive.flush();
  await eraseItems(drive, ids);
}

async function pauseUploads(ids: string[]) {
  for (const doc of ids)
    await command("pause_file_transfer", { doc, direction: "up" });
}

export async function cancelTransfers(drive: Notebook): Promise<Cancelled> {
  stopImports();
  await whenImportsEnd();
  const downloads = await command<number>("cancel_downloads");
  const { fresh, updated } = await unsentFiles(drive);

  await eraseFresh(drive, fresh);
  await pauseUploads(updated);

  return {
    erased: fresh.length,
    paused: updated.length,
    downloads: Number.isSafeInteger(downloads) ? downloads : 0,
  };
}
