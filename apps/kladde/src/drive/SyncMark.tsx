import {
  Check,
  Cloud,
  CloudDownload,
  CloudUpload,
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
