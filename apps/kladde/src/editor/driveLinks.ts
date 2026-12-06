import type { Notebook } from "../notebook/notebook";
import type { DriveItem } from "../drive/drive";

export type DriveLinkFamily = "folder" | "image" | "video" | "audio" | "file";

export interface DriveLinkTarget {
  id: string;
  kind: "file" | "folder";
  name: string;
  size: number;
  family: DriveLinkFamily;
  trashed: boolean;
}

type DriveTools = typeof import("../drive/drive");

const FAMILIES: [RegExp, DriveLinkFamily][] = [
  [/^image\//, "image"],
  [/^video\//, "video"],
  [/^audio\//, "audio"],
];

let drive: Notebook | null = null;
let tools: DriveTools | null = null;
let warming: Promise<void> | null = null;
const watchers = new Set<() => void>();

function changed() {
  for (const watcher of watchers) watcher();
}

async function warm() {
  const [{ existingDrive }, loaded] = await Promise.all([
    import("../drive/useDrive"),
    import("../drive/drive"),
  ]);
  const found = await existingDrive();

  if (!found) return;
  tools = loaded;
  drive = found;
  found.subscribe(changed);
  changed();
}

export function warmDriveLinks() {
  warming ??= warm().catch(() => {
    warming = null;
  });

  return warming;
}

export function watchDriveLinks(watcher: () => void) {
  watchers.add(watcher);

  return () => {
    watchers.delete(watcher);
  };
}

export function familyOf(item: Pick<DriveItem, "kind" | "type">) {
  if (item.kind === "folder") return "folder";

  return FAMILIES.find(([pattern]) => pattern.test(item.type))?.[1] ?? "file";
}

export function linkTarget(item: DriveItem, trashed: boolean): DriveLinkTarget {
  return {
    id: item.id,
    kind: item.kind,
    name: item.name,
    size: item.kind === "file" ? item.size : 0,
    family: familyOf(item),
    trashed,
  };
}

export function driveTarget(id: string): DriveLinkTarget | null {
  const page = drive?.pages.get(id);
  const item = page && tools?.driveItem(page);

  if (!drive || !tools || !item) return null;

  return linkTarget(item, tools.isInTrash(drive, item));
}
