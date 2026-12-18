import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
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

async function waitingAmong(drive: Notebook, files: Shown[]) {
  const waiting = new Set<string>();

  for (let start = 0; start < files.length; start += STATES_AT_ONCE) {
    const batch = files.slice(start, start + STATES_AT_ONCE);
    const asked = new Set(batch.map((file) => file.doc));
    const states = await command<unknown>("drive_file_states", {
      space: drive.id,
      files: batch,
    }).catch(() => null);

    for (const [doc, state] of checkedStates(states, asked))
      if (state === "waiting") waiting.add(doc);
  }

  return waiting;
}

export async function unfinishedFiles(drive: Notebook, files: DriveItem[]) {
  const shown = files.flatMap((file) =>
    file.revision ? [{ doc: file.id, revision: file.revision }] : [],
  );
  const waiting = await waitingAmong(drive, shown);

  return files
    .filter((file) => !file.revision || waiting.has(file.id))
    .map((file) => file.id);
}

export async function removeItems(
  drive: Notebook,
  ids: string[],
  now = Date.now(),
) {
  await drive.pages.whole();
  const unfinished = await unfinishedFiles(drive, liveFiles(drive, ids));

  for (const id of ids) await drive.trashBranch(id, now);
  await eraseItems(drive, unfinished);

  return unfinished;
}
