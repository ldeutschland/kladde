import type { Word } from "../locale/locale";
import type { DriveItem } from "./drive";

export const KINDS = [
  "folder",
  "image",
  "pdf",
  "document",
  "spreadsheet",
  "presentation",
  "audio",
  "video",
  "text",
  "archive",
  "other",
] as const;

export type Kind = (typeof KINDS)[number];

export const KIND_GROUPS: Record<Kind, Word> = {
  folder: "driveFolders",
  image: "driveImages",
  pdf: "drivePdfs",
  document: "driveDocuments",
  spreadsheet: "driveSpreadsheets",
  presentation: "drivePresentations",
  audio: "driveAudio",
  video: "driveVideos",
  text: "driveTexts",
  archive: "driveArchives",
  other: "driveOtherFiles",
};

export const KIND_NAMES: Record<Kind, Word> = {
  folder: "driveFolder",
  image: "driveKindImage",
  pdf: "driveKindPdf",
  document: "driveKindDocument",
  spreadsheet: "driveKindSpreadsheet",
  presentation: "driveKindPresentation",
  audio: "driveKindAudio",
  video: "driveKindVideo",
  text: "driveKindText",
  archive: "driveKindArchive",
  other: "file",
};

const EXTENSIONS = new Map<string, Kind>([
  ...extensions(
    "image",
    "jpg jpeg png gif heic heif webp tif tiff bmp avif svg",
  ),
  ...extensions("pdf", "pdf"),
  ...extensions("document", "doc docx odt rtf pages"),
  ...extensions("spreadsheet", "xls xlsx ods numbers csv tsv"),
  ...extensions("presentation", "ppt pptx odp key"),
  ...extensions("audio", "m4a mp3 wav aac ogg oga flac caf aiff opus"),
  ...extensions("video", "mp4 m4v mov webm mkv avi"),
  ...extensions("text", "txt md markdown json xml log yaml yml"),
  ...extensions("archive", "zip gz tgz tar 7z rar"),
]);

const TYPE_PREFIXES: [string, Kind][] = [
  ["image/", "image"],
  ["application/pdf", "pdf"],
  ["audio/", "audio"],
  ["video/", "video"],
  ["text/", "text"],
];

const EXTENSION = /\.([^.]{1,10})$/;

function extensions(kind: Kind, names: string): [string, Kind][] {
  return names.split(" ").map((name) => [name, kind]);
}

export function extensionOf(name: string) {
  return EXTENSION.exec(name)?.[1].toLowerCase() ?? "";
}

export function kindOf(item: DriveItem): Kind {
  if (item.kind === "folder") return "folder";
  const known = EXTENSIONS.get(extensionOf(item.name));

  if (known) return known;

  return (
    TYPE_PREFIXES.find(([prefix]) => item.type.startsWith(prefix))?.[1] ??
    "other"
  );
}

export function kindRank(item: DriveItem) {
  return KINDS.indexOf(kindOf(item));
}
