import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { isAddedHere } from "./adding";
import { driveItem, eraseItems, type DriveItem } from "./drive";
import { checkedStates } from "./fileStates";

const STATES_AT_ONCE = 5_000;

interface Shown {
  doc: string;
  revision: string;
}

function liveFiles(drive: Notebook, ids: string[]) {
  const files = new Map<string, DriveItem>();

  for (const id of ids.flatMap((root) => drive.branch(root))) {
    const page = drive.pages.get(id);
    const item = page && !page.archived ? driveItem(page) : null;

    if (item?.kind === "file") files.set(item.id, item);
  }

  return [...files.values()];
}

async function waitingAmong(drive: Notebook, files: Shown[], onlyNew: boolean) {
  const waiting = new Set<string>();

  for (let start = 0; start < files.length; start += STATES_AT_ONCE) {
    const batch = files.slice(start, start + STATES_AT_ONCE);
    const asked = new Set(batch.map((file) => file.doc));
    const states = await command<unknown>("drive_file_states", {
      space: drive.id,
      files: batch,
      onlyNew,
    }).catch(() => null);

    for (const [doc, state] of checkedStates(states, asked))
      if (state === "waiting") waiting.add(doc);
  }

  return waiting;
}

async function notUploaded(
  drive: Notebook,
  files: DriveItem[],
  onlyNew: boolean,
) {
  const shown = files.flatMap((file) =>
    file.revision ? [{ doc: file.id, revision: file.revision }] : [],
  );
  const waiting = await waitingAmong(drive, shown, onlyNew);

  return files
    .filter((file) => isAddedHere(file.id) || waiting.has(file.id))
    .map((file) => file.id);
}

export function unfinishedFiles(drive: Notebook, files: DriveItem[]) {
  return notUploaded(drive, files, false);
}

export function unfinishedNewFiles(drive: Notebook, files: DriveItem[]) {
  return notUploaded(drive, files, true);
}

export async function removeItems(
  drive: Notebook,
  ids: string[],
  now = Date.now(),
) {
  await drive.pages.whole();
  const unfinished = await unfinishedNewFiles(drive, liveFiles(drive, ids));

  for (const id of ids) await drive.trashBranch(id, now);
  await eraseItems(drive, unfinished);

  return unfinished;
}
