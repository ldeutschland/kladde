import type { Entry } from "../notebook/notebook";
import {
  FILE_ID,
  FILE_PART_BYTES,
  type StoredParts,
  storedParts,
} from "../files/attachments";

export const MAX_NAME_CHARS = 255;
export const MAX_REVISIONS = 64;
export const MAX_REVISION_PARTS = 2048;
export const MAX_FILE_BYTES = MAX_REVISION_PARTS * FILE_PART_BYTES;
const MAX_TYPE_LENGTH = 127;
const MAX_TIME_MS = 32_503_680_000_000;
const MEDIA_TYPE = /^[a-z0-9.+-]+\/[a-z0-9.+-]+$/;
const HIDDEN = /[\p{Cc}‪-‮⁦-⁩]/u;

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

  return stateOf(revisions.slice(0, MAX_REVISIONS));
}

export function recordRevision(
  entry: Entry,
  stored: StoredParts,
  meta: RevisionMeta,
  base: string | null,
): Revision {
  const revision: Revision = {
    id: crypto.randomUUID(),
    ...meta,
    parts: stored.parts,
    sha256: stored.sha256,
    base,
    at: Date.now(),
    dropped: false,
  };

  readRevision(revision.id, revision);
  const { id, ...listed } = revision;

  entry.doc.getMap("files").set(id, listed);

  return revision;
}
