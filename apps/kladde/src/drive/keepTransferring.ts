import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { childIndex, driveItem, type ChildIndex } from "./drive";

export const LARGE_WORK = 16 * 1024 * 1024;
const MAX_DEPTH = 64;

function bytesIn(index: ChildIndex, id: string, depth: number): number {
  if (depth > MAX_DEPTH) return 0;

  return (index.get(id) ?? []).reduce((total, page) => {
    const item = driveItem(page);

    if (!item) return total;

    return (
      total +
      (item.kind === "file" ? item.size : bytesIn(index, item.id, depth + 1))
    );
  }, 0);
}

export function bytesBelow(drive: Notebook, ids: string[]) {
  const index = childIndex(drive);

  return ids.reduce((total, id) => {
    const item = drive.pages.get(id);
    const shown = item ? driveItem(item) : null;

    if (!shown || shown.archived) return total;

    return total + (shown.kind === "file" ? shown.size : bytesIn(index, id, 0));
  }, 0);
}

export function keepTransferring(bytes: number, title: string) {
  if (bytes < LARGE_WORK) return;
  void command("drive_keep_transferring", { title }).catch(() => undefined);
}
