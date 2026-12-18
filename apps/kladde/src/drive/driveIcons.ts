import {
  File,
  FileArchive,
  FileAudio,
  FileImage,
  FileSpreadsheet,
  FileText,
  FileVideo,
  Folder,
  type LucideIcon,
} from "lucide-react";
import type { DriveItem } from "./drive";

const TYPE_ICONS: [RegExp, LucideIcon][] = [
  [/^image\//, FileImage],
  [/^video\//, FileVideo],
  [/^audio\//, FileAudio],
  [/^(text\/|application\/pdf$)/, FileText],
  [/(spreadsheet|csv|excel)/, FileSpreadsheet],
  [/(zip|compressed|archive|tar)/, FileArchive],
];

export function iconOf(item: DriveItem) {
  if (item.kind === "folder") return Folder;

  return TYPE_ICONS.find(([pattern]) => pattern.test(item.type))?.[1] ?? File;
}
