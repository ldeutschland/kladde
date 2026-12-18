import {
  Check,
  TriangleAlert,
  Cloud,
  CloudDownload,
  CloudUpload,
  Pin,
  type LucideIcon,
} from "lucide-react";
import type { T, Word } from "../locale/locale";
import type { FileSync } from "./fileStates";

const MARKS: Partial<Record<FileSync, [LucideIcon, Word]>> = {
  cloud: [Cloud, "driveStateCloud"],
  waiting: [CloudUpload, "driveStateWaiting"],
  uploading: [CloudUpload, "driveStateUploading"],
  downloading: [CloudDownload, "driveStateDownloading"],
  synced: [Check, "driveStateSynced"],
};

export function syncWord(state: FileSync | undefined, t: T) {
  const mark = state && MARKS[state];

  return mark ? t(mark[1]) : "";
}

export function SyncMark({ state, t }: { state?: FileSync; t: T }) {
  const mark = state && MARKS[state];

  if (!mark) return null;
  const [Icon, word] = mark;

  return (
    <span
      className="drivestate"
      data-state={state}
      role="img"
      aria-label={t(word)}
      title={t(word)}
    >
      <Icon />
    </span>
  );
}

export function PinMark({ pinned, t }: { pinned: boolean; t: T }) {
  if (!pinned) return null;

  return (
    <span
      className="drivestate drivepin"
      role="img"
      aria-label={t("driveOffline")}
      title={t("driveOffline")}
    >
      <Pin />
    </span>
  );
}

export function ConflictMark({ conflict, t }: { conflict?: boolean; t: T }) {
  if (!conflict) return null;

  return (
    <span
      className="drivestate driveconflictmark"
      role="img"
      aria-label={t("driveConflictMark")}
      title={t("driveConflictMark")}
    >
      <TriangleAlert />
    </span>
  );
}
