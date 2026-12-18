import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import { childIndex, driveItem, type DriveItem } from "./drive";
import { MAX_IMPORT_DEPTH, MAX_IMPORT_FILES, TOO_MANY } from "./importing";

export interface ExportFile {
  name: string;
  doc: string;
  revision: string;
}

export interface ExportEntry {
  folders: string[];
  file: ExportFile | null;
}

export function exportEntries(drive: Notebook, folder: string) {
  const index = childIndex(drive);
  const entries: ExportEntry[] = [];
  const walk = (id: string, folders: string[]) => {
    if (folders.length > MAX_IMPORT_DEPTH || entries.length >= MAX_IMPORT_FILES)
      throw Error(TOO_MANY);
    const children = (index.get(id) ?? []).flatMap(
      (page) => driveItem(page) ?? [],
    );

    if (!children.length) entries.push({ folders, file: null });

    for (const item of children) {
      if (item.kind === "folder") walk(item.id, [...folders, item.name]);
      else if (item.revision) {
        const file = { name: item.name, doc: item.id, revision: item.revision };

        entries.push({ folders, file });
      }
    }
  };

  walk(folder, []);

  return entries;
}

export async function exportFolder(drive: Notebook, folder: DriveItem) {
  const entries = exportEntries(drive, folder.id);

  await drive.flush();

  return command<string>("drive_export_folder", {
    space: drive.id,
    name: folder.name,
    entries,
  });
}
