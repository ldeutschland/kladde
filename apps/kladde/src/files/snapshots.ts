import type { T, Word } from "../locale/locale";
import { command } from "../platform/native";

export type SnapshotKind = "daily" | "manual" | "before-restore";

export interface Snapshot {
  id: string;
  time: number;
  kind: SnapshotKind;
  bytes: number;
  contents: { notebooks: number; pages: number } | null;
}

export interface SnapshotOverview {
  snapshots: Snapshot[];
  problem: string | null;
}

const KIND_WORDS: Record<SnapshotKind, Word> = {
  daily: "snapshotDaily",
  manual: "snapshotManual",
  "before-restore": "snapshotBeforeRestore",
};

const PROBLEM_WORDS: Record<string, Word> = {
  "Snapshots unavailable": "snapshotsUnavailable",
  "Unknown snapshot": "snapshotUnknown",
  "The notebook is busy, try again in a moment": "snapshotBusy",
  "Not enough free storage for a snapshot": "snapshotNoRoom",
  "The snapshot could not be written": "snapshotCopyFailed",
  "The notebook database is damaged": "snapshotLiveDamaged",
  "This snapshot is damaged": "snapshotDamaged",
  "There is no notebook to keep yet": "snapshotEmpty",
  "The notebook could not be replaced": "snapshotSwapFailed",
  "The notebook was restored and is reopening": "snapshotReopening",
};

export function snapshotKind(kind: SnapshotKind, t: T) {
  return t(KIND_WORDS[kind]);
}

export function snapshotProblem(problem: unknown, t: T) {
  const text = String(problem).replace(/^Error: /, "");
  const word = PROBLEM_WORDS[text];

  return word ? t(word) : text;
}

export function listSnapshots() {
  return command<SnapshotOverview>("snapshots");
}

export function takeSnapshot() {
  return command("take_snapshot");
}

export async function restoreSnapshot(id: string) {
  await command("restore_snapshot", { id });
  location.reload();
}
