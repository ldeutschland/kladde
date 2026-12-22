import { useEffect, useState } from "react";
import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";
import type { FileTransfer } from "../files/transferPace";
import { useTransfers } from "../files/useTransfers";
import type { DriveItem } from "./drive";
import { watchPins } from "./usePins";

export type FileSync =
  "cloud" | "waiting" | "synced" | "local" | "uploading" | "downloading";

const STORED: FileSync[] = ["cloud", "waiting", "synced", "local"];
const MAX_SHOWN = 5_000;

export function checkedStates(value: unknown, asked: ReadonlySet<string>) {
  const states = new Map<string, FileSync>();

  if (!Array.isArray(value)) return states;

  for (const pair of value.slice(0, MAX_SHOWN)) {
    if (!Array.isArray(pair) || pair.length !== 2) continue;
    const [doc, state] = pair as unknown[];
    const known = STORED.find((stored) => stored === state);

    if (typeof doc === "string" && asked.has(doc) && known)
      states.set(doc, known);
  }

  return states;
}

export function withTransfers(
  states: ReadonlyMap<string, FileSync>,
  files: FileTransfer[],
  space: string,
) {
  const merged = new Map(states);

  for (const file of files)
    if (file.space === space)
      merged.set(
        file.doc,
        file.direction === "up" ? "uploading" : "downloading",
      );

  return merged;
}

export function shownFiles(items: DriveItem[]) {
  return items
    .flatMap((item) =>
      item.kind === "file" && item.revision
        ? [{ doc: item.id, revision: item.revision }]
        : [],
    )
    .slice(0, MAX_SHOWN);
}

export function useFileStates(drive: Notebook, items: DriveItem[]) {
  const { overview } = useTransfers();
  const [states, setStates] = useState(new Map<string, FileSync>());
  const [asks, setAsks] = useState(0);
  const files = shownFiles(items);
  const asked = files.map((file) => file.doc + file.revision).join();
  const moving = overview.files
    .filter((file) => file.space === drive.id)
    .map((file) => file.direction + file.doc)
    .sort()
    .join();

  useEffect(() => watchPins(() => setAsks((count) => count + 1)), []);

  useEffect(() => {
    let live = true;
    const docs = new Set(files.map((file) => file.doc));

    command<unknown>("drive_file_states", { space: drive.id, files }).then(
      (value) => live && setStates(checkedStates(value, docs)),
      () => live && setStates(new Map()),
    );

    return () => {
      live = false;
    };
  }, [drive, asked, moving, asks]);

  return withTransfers(states, overview.files, drive.id);
}
