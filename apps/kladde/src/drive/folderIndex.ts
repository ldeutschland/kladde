import { treeParent, type Notebook } from "../notebook/notebook";
import { driveItem, type DriveItem } from "./drive";

export type FolderIndex = Map<string | null, DriveItem[]>;

export function folderIndex(drive: Notebook, lang: string): FolderIndex {
  const index: FolderIndex = new Map();
  const collator = new Intl.Collator(lang, { numeric: true });

  for (const page of drive.pages.values()) {
    const item = page.kind === "folder" && !page.archived && driveItem(page);

    if (!item) continue;
    const parent = treeParent(drive.pages, page);
    const siblings = index.get(parent);

    if (siblings) siblings.push(item);
    else index.set(parent, [item]);
  }

  index.forEach((folders) =>
    folders.sort((a, b) => collator.compare(a.name, b.name)),
  );

  return index;
}
