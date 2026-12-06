import { useEffect, useState } from "react";
import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import type { DriveItem } from "./drive";
import { shownFiles } from "./fileStates";
import { applyFixes, checkedHeads, conflictsOf } from "./headFixes";
import { useDriveChanges } from "./useDrive";

const NONE: ReadonlySet<string> = new Set();

export function useHeads(drive: Notebook, items: DriveItem[]) {
  const [conflicts, setConflicts] = useState(NONE);
  const changes = useDriveChanges();
  const files = shownFiles(items);
  const asked = files.map((file) => file.doc + file.revision).join();

  useEffect(() => {
    let live = true;
    const docs = new Set(files.map((file) => file.doc));

    command<unknown>("drive_heads", { space: drive.id, files }).then(
      (value) => {
        if (!live) return;
        const views = checkedHeads(value, docs);

        setConflicts(conflictsOf(views));
        if (applyFixes(drive, views)) void drive.flush();
      },
      () => live && setConflicts(NONE),
    );

    return () => {
      live = false;
    };
  }, [drive, asked, changes, drive.saves]);

  return conflicts;
}
