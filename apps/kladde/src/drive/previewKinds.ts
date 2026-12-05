import { isTauri } from "@tauri-apps/api/core";
import { IMAGE, PLAYABLE } from "../files/attachments";
import type { DriveItem } from "./drive";

export type PreviewKind = "image" | "pdf" | "media" | "text";

const IMAGE_NAME = /\.(png|jpe?g|webp|gif|avif)$/i;
const PDF_NAME = /\.pdf$/i;
const MEDIA_NAME = /\.(mp3|ogg|oga|m4a|aac|wav|mp4|m4v)$/i;
const QUICKTIME = "video/quicktime";
const QUICKTIME_NAME = /\.mov$/i;
const TEXT_TYPE = /^(text\/(plain|markdown|csv)|application\/json)?$/;
const TEXT_NAME = /\.(txt|md|markdown|csv|json|log)$/i;

export const MAX_TEXT_BYTES = 2 * 1024 * 1024;

export function previewKind(item: DriveItem): PreviewKind | null {
  if (item.kind !== "file") return null;
  const { name, type, size } = item;

  if (IMAGE.test(type) && IMAGE_NAME.test(name)) return "image";
  if (type === "application/pdf" && PDF_NAME.test(name)) return "pdf";
  if (PLAYABLE.test(type) && MEDIA_NAME.test(name)) return "media";
  if (type === QUICKTIME && QUICKTIME_NAME.test(name)) return "media";
  if (TEXT_TYPE.test(type) && TEXT_NAME.test(name) && size <= MAX_TEXT_BYTES)
    return "text";

  return null;
}

const QUICK_LOOK =
  /\.(docx?|heic|heif|key|mov|numbers|odp|ods|odt|pages|pptx?|psd|rtf|tiff?|xlsx?|zip)$/i;

export function quickLookable(item: DriveItem) {
  return (
    item.kind === "file" &&
    isTauri() &&
    !previewKind(item) &&
    QUICK_LOOK.test(item.name)
  );
}
