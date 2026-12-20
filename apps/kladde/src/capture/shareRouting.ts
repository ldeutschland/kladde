import { FILE_ID } from "../files/attachments";

export type SharedContent = "file" | "text" | "clip";

export type SharePlace =
  | { kind: "quickNotes"; space: string | null }
  | { kind: "webClips"; space: string | null }
  | { kind: "notebook"; space: string }
  | { kind: "page"; space: string; id: string }
  | { kind: "database"; space: string; id: string }
  | { kind: "folder"; space: string; id: string }
  | { kind: "driveInbox" };

export interface Routing {
  content: SharedContent;
  batch: string;
  index: number;
  title: string;
  place: SharePlace;
}

const CONTENTS: SharedContent[] = ["file", "text", "clip"];
const MAX_INDEX = 255;
const MAX_TITLE_CHARS = 200;

type Raw = Record<string, unknown>;

function isRaw(value: unknown): value is Raw {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function isId(value: unknown): value is string {
  return typeof value === "string" && FILE_ID.test(value);
}

function optionalSpace(raw: Raw) {
  if (raw.space === undefined || raw.space === null) return null;

  return isId(raw.space) ? raw.space : undefined;
}

function virtualPlace(raw: Raw): SharePlace | null {
  const space = optionalSpace(raw);

  if (space === undefined) return null;
  if (raw.kind === "quickNotes") return { kind: "quickNotes", space };
  if (raw.kind === "webClips") return { kind: "webClips", space };

  return null;
}

function storedPlace(raw: Raw): SharePlace | null {
  if (!isId(raw.space)) return null;
  if (raw.kind === "notebook") return { kind: "notebook", space: raw.space };
  if (!isId(raw.id)) return null;
  if (raw.kind === "page" || raw.kind === "database" || raw.kind === "folder")
    return { kind: raw.kind, space: raw.space, id: raw.id };

  return null;
}

export function checkedPlace(value: unknown): SharePlace | null {
  if (!isRaw(value)) return null;
  if (value.kind === "driveInbox") return { kind: "driveInbox" };

  return virtualPlace(value) ?? storedPlace(value);
}

export function placeTakes(place: SharePlace, content: SharedContent) {
  if (place.kind === "folder" || place.kind === "driveInbox")
    return content === "file";
  if (place.kind === "webClips") return content === "clip";

  return true;
}

function plainTitle(value: unknown): value is string {
  return (
    typeof value === "string" &&
    [...value].length <= MAX_TITLE_CHARS &&
    !/\p{Cc}/u.test(value)
  );
}

export function checkedRouting(value: unknown): Routing | null {
  if (!isRaw(value)) return null;
  const { content, batch, index, title } = value;
  const place = checkedPlace(value.place);

  if (!CONTENTS.includes(content as SharedContent) || !isId(batch)) return null;
  if (!Number.isSafeInteger(index) || (index as number) < 0) return null;
  if ((index as number) > MAX_INDEX || !plainTitle(title) || !place)
    return null;
  if (!placeTakes(place, content as SharedContent)) return null;

  return {
    content: content as SharedContent,
    batch,
    index: index as number,
    title,
    place,
  };
}

export function isDrivePlace(place: SharePlace) {
  return place.kind === "folder" || place.kind === "driveInbox";
}
