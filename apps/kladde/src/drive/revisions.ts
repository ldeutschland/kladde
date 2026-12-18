import type { Entry } from "../notebook/notebook";
import {
  FILE_ID,
  FILE_PART_BYTES,
  type StoredParts,
  storedParts,
} from "../files/attachments";

export const MAX_NAME_CHARS = 255;
export const MAX_REVISIONS = 64;
export const MAX_REVISION_PARTS = 8192;
export const MAX_FILE_BYTES = MAX_REVISION_PARTS * FILE_PART_BYTES;
export const MAX_KEPT_REVISIONS = 31;
export const MAX_KEPT_PARTS = 16_384;
export const DEVICE_KINDS = ["mac", "iphone", "ipad", "web"] as const;
const MAX_TYPE_LENGTH = 127;
const MAX_TIME_MS = 32_503_680_000_000;
const MEDIA_TYPE = /^[a-z0-9.+-]+\/[a-z0-9.+-]+$/;
const HIDDEN = /[\p{Cc}‪-‮⁦-⁩]/u;

export type DeviceKind = (typeof DEVICE_KINDS)[number];

export interface Revision {
  id: string;
  name: string;
  type: string;
  size: number;
  parts: string[];
  sha256: string[];
  base: string | null;
  at: number;
  modified: number;
  dropped: boolean;
  by: DeviceKind | null;
}

export interface FileState {
  current: Revision | null;
  heads: string[];
  revisions: Revision[];
  conflict: boolean;
}

export interface RevisionMeta {
  name: string;
  type: string;
  size: number;
  modified: number;
}

export function validName(name: unknown): name is string {
  if (typeof name !== "string") return false;
  const chars = [...name].length;

  return (
    chars > 0 &&
    chars <= MAX_NAME_CHARS &&
    !name.includes("/") &&
    !HIDDEN.test(name)
  );
}

export function validType(type: unknown): type is string {
  return (
    type === "" ||
    (typeof type === "string" &&
      type.length <= MAX_TYPE_LENGTH &&
      MEDIA_TYPE.test(type))
  );
}

function validTime(value: unknown): value is number {
  return (
    Number.isSafeInteger(value) &&
    (value as number) >= 0 &&
    (value as number) <= MAX_TIME_MS
  );
}

function fitsParts(size: unknown, parts: number): size is number {
  if (!Number.isSafeInteger(size) || (size as number) < 0) return false;
  const full = parts * FILE_PART_BYTES;

  return (
    (size as number) <= full &&
    ((size as number) > full - FILE_PART_BYTES || (parts === 1 && size === 0))
  );
}

function baseOf(value: unknown, id: string) {
  if (value === undefined || value === null) return null;
  if (typeof value !== "string" || !FILE_ID.test(value) || value === id)
    throw Error("Invalid revision");

  return value;
}

function deviceOf(value: unknown): DeviceKind | null {
  return DEVICE_KINDS.find((kind) => kind === value) ?? null;
}

function partsOf(fields: Record<string, unknown>): StoredParts {
  const stored = storedParts(fields);

  if (stored.parts.length > MAX_REVISION_PARTS) throw Error("Invalid revision");

  return stored;
}

function readRevision(id: string, value: unknown): Revision {
  const fields = (value ?? {}) as Record<string, unknown>;
  const { name, type = "", size, at, modified, dropped } = fields;
  const { parts, sha256 } = partsOf(fields);

  if (!FILE_ID.test(id) || !validName(name) || !validType(type))
    throw Error("Invalid revision");
  if (!fitsParts(size, parts.length) || !validTime(at) || !validTime(modified))
    throw Error("Invalid revision");

  return {
    id,
    name,
    type,
    size,
    parts,
    sha256,
    base: baseOf(fields.base, id),
    at,
    modified,
    dropped: dropped === true,
    by: deviceOf(fields.by),
  };
}

export function revisionOf(id: string, value: unknown): Revision | null {
  try {
    return readRevision(id, value);
  } catch {
    return null;
  }
}

export function headsOf(revisions: Revision[]) {
  const superseded = new Set(
    revisions.flatMap((revision) => revision.base ?? []),
  );

  return revisions
    .filter((revision) => !revision.dropped && !superseded.has(revision.id))
    .map((revision) => revision.id);
}

function newerFirst(a: Revision, b: Revision) {
  if (a.at !== b.at) return b.at - a.at;

  return a.id < b.id ? 1 : a.id > b.id ? -1 : 0;
}

export function stateOf(revisions: Revision[]): FileState {
  const sorted = [...revisions].sort(newerFirst);
  const heads = headsOf(sorted);
  const current =
    sorted.find((revision) => heads.includes(revision.id)) ?? null;

  return { current, heads, revisions: sorted, conflict: heads.length > 1 };
}

export function fileState(entry: Entry): FileState {
  const files = entry.doc.getMap<unknown>("files");
  const revisions = [...files.entries()].flatMap(
    ([id, value]) => revisionOf(id, value) ?? [],
  );

  return stateOf(revisions.sort(newerFirst).slice(0, MAX_REVISIONS));
}

export function partCount(size: number) {
  return Math.max(1, Math.ceil(size / FILE_PART_BYTES));
}

function listedParts(state: FileState) {
  return state.revisions.reduce(
    (total, revision) => total + revision.parts.length,
    0,
  );
}

export function hasRoom(state: FileState, parts: number) {
  return (
    state.revisions.length < MAX_KEPT_REVISIONS &&
    listedParts(state) + parts <= MAX_KEPT_PARTS
  );
}

export function hasRoomToKeep(state: FileState) {
  return (
    state.revisions.length < MAX_KEPT_REVISIONS &&
    listedParts(state) <= MAX_KEPT_PARTS
  );
}

export function recordRevision(
  entry: Entry,
  stored: StoredParts,
  meta: RevisionMeta,
  base: string | null,
  by?: DeviceKind,
): Revision {
  const revision: Revision = {
    id: crypto.randomUUID(),
    name: meta.name,
    type: meta.type,
    size: meta.size,
    modified: meta.modified,
    parts: stored.parts,
    sha256: stored.sha256,
    base,
    at: Date.now(),
    dropped: false,
    by: by ?? null,
  };

  if (entry.doc.getMap("files").size >= MAX_REVISIONS)
    throw Error("Too many versions");
  readRevision(revision.id, revision);
  const { id, by: device, ...listed } = revision;

  entry.doc
    .getMap("files")
    .set(id, device ? { ...listed, by: device } : listed);

  return revision;
}
