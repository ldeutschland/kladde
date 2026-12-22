import { isTauri } from "@tauri-apps/api/core";
import { command, fileBase64 } from "../platform/native";
import { cleanName, download } from "./download";
import type { Notebook, Entry } from "../notebook/notebook";

export const FILE_PART_BYTES = 8 * 1024 * 1024;
const MAX_FILE_PARTS = 65536;

export const FILE_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export const SHA256 = /^[0-9a-f]{64}$/;

export interface FileMeta {
  type: string;
  name: string;
  size: number;
  parts?: string[];
}

export interface StoredParts {
  parts: string[];
  sha256: string[];
}

export function listedParts(value: unknown) {
  if (value === undefined) return undefined;
  if (!Array.isArray(value) || !value.length || value.length > MAX_FILE_PARTS)
    throw Error("Invalid file");
  const parts = value.map((part) => {
    if (typeof part !== "string" || !FILE_ID.test(part))
      throw Error("Invalid file");

    return part;
  });

  if (new Set(parts).size !== parts.length) throw Error("Invalid file");

  return parts;
}

export function storedParts(value: unknown): StoredParts {
  const { parts, sha256 } = (value ?? {}) as Record<string, unknown>;
  const listed = listedParts(parts);

  if (
    !listed ||
    !Array.isArray(sha256) ||
    sha256.length !== listed.length ||
    !sha256.every((hash) => typeof hash === "string" && SHA256.test(hash))
  )
    throw Error("Invalid file");

  return { parts: listed, sha256: sha256 as string[] };
}

export async function contentHash(data: Blob) {
  return bytesHash(await data.arrayBuffer());
}

export async function bytesHash(data: BufferSource) {
  const digest = await crypto.subtle.digest("SHA-256", data);

  return Array.from(new Uint8Array(digest), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
}

export function fileMeta(entry: Entry, id: string): FileMeta | undefined {
  const stored: unknown = entry.doc.getMap("files").get(id);

  if (!stored || typeof stored !== "object") return undefined;
  const { type, name, size, parts } = stored as Record<string, unknown>;

  return {
    type: typeof type === "string" ? type : "",
    name: typeof name === "string" ? name : "",
    size: typeof size === "number" && size >= 0 ? size : 0,
    parts: listedParts(parts),
  };
}

export const IMAGE = /^image\/(png|jpeg|webp|gif|avif)$/;
export const PLAYABLE =
  /^(audio\/(mpeg|ogg|mp4|x-m4a|aac|wav|x-wav)|video\/(mp4|quicktime))$/;
const STREAM_ORIGIN = "kladde-media://localhost";

const LOCAL_FILE = /^kladde-file:[0-9a-f-]{36}$/;

function isViewable(type: string) {
  return IMAGE.test(type) || PLAYABLE.test(type);
}

export const FILE_RETRY_MS = [2000, 5000, 10000, 20000, 40000, 60000];
const NOT_YET = /Download (failed|denied)|File not uploaded yet/;
const NOT_UPLOADED = /File not uploaded yet/;
const PATIENT_MS = 5000;
const PATIENT_TRIES = 120;

export type FileWait = "upload" | "offline" | "retry";
export type Waited = (wait: FileWait | null) => void;

export function arrivesLater(problem: unknown, attempt: number) {
  return attempt < FILE_RETRY_MS.length && NOT_YET.test(String(problem));
}

export function fileWait(problem: unknown): FileWait | null {
  const text = String(problem);

  if (NOT_UPLOADED.test(text)) return "upload";
  if (!NOT_YET.test(text)) return null;

  return globalThis.navigator?.onLine === false ? "offline" : "retry";
}

export function patientDelay(problem: unknown, attempt: number) {
  const wait = fileWait(problem);

  if (wait === "retry") return FILE_RETRY_MS[attempt] ?? null;
  if (wait && attempt < PATIENT_TRIES) return PATIENT_MS;

  return null;
}

function retryIn(problem: unknown, attempt: number, patient: boolean) {
  if (patient) return patientDelay(problem, attempt);

  return arrivesLater(problem, attempt) ? FILE_RETRY_MS[attempt] : null;
}

async function awaitedPart(
  book: Notebook,
  doc: string,
  id: string,
  waited?: Waited,
) {
  for (let attempt = 0; ; attempt++) {
    try {
      const bytes = await command<ArrayBuffer>("read_file", {
        space: book.id,
        doc,
        id,
        binary: true,
      });

      waited?.(null);

      return bytes;
    } catch (problem) {
      const delay = retryIn(problem, attempt, !!waited);

      if (delay === null) throw problem;
      waited?.(fileWait(problem));
      await new Promise((done) => setTimeout(done, delay));
    }
  }
}

type FileBlock = "file" | "image" | "audio" | "video";

export function blockTypeFor(type: string): FileBlock {
  if (!isViewable(type)) return "file";

  return type.slice(0, type.indexOf("/")) as FileBlock;
}

export function fileBlockType(file: File): FileBlock {
  return blockTypeFor(file.type);
}

export async function fileBlob(
  book: Notebook,
  entry: Entry,
  id: string,
  type = "application/octet-stream",
  waited?: Waited,
) {
  const parts = fileMeta(entry, id)?.parts ?? [id];
  const loaded: ArrayBuffer[] = [];

  for (const part of parts)
    loaded.push(await awaitedPart(book, entry.id, part, waited));

  return new Blob(loaded, { type });
}

async function storeParts(book: Notebook, doc: string, file: Blob) {
  const stored: StoredParts = { parts: [], sha256: [] };

  for (let offset = 0; offset === 0 || offset < file.size;) {
    const part = file.slice(offset, offset + FILE_PART_BYTES);
    const hash = await contentHash(part);
    const id = await command<string>("add_file", {
      space: book.id,
      doc,
      data: await fileBase64(part),
    });

    if (typeof id !== "string" || !FILE_ID.test(id))
      throw Error("Invalid file");
    stored.parts.push(id);
    stored.sha256.push(hash);
    offset += FILE_PART_BYTES;
  }

  if (stored.parts.length > MAX_FILE_PARTS) throw Error("Invalid file");

  return stored;
}

export function recordFile(
  entry: Entry,
  stored: StoredParts,
  meta: Omit<FileMeta, "parts">,
) {
  const { parts, sha256 } = stored;
  const id = parts.length === 1 ? parts[0] : crypto.randomUUID();
  const listed = parts.length === 1 ? {} : { parts };

  entry.doc.getMap("files").set(id, { ...meta, ...listed, sha256 });

  return id;
}

export async function saveFile(book: Notebook, entry: Entry, file: File) {
  await book.flush();
  const stored = await storeParts(book, entry.id, file);
  const id = recordFile(entry, stored, {
    type: file.type,
    name: file.name.slice(0, 255),
    size: file.size,
  });

  return "kladde-file:" + id;
}

export async function copyFile(
  source: Notebook,
  from: Entry,
  destination: Notebook,
  to: Entry,
  id: string,
  newName?: string,
) {
  const meta = fileMeta(from, id);

  if (!meta) return undefined;
  const stored: StoredParts = { parts: [], sha256: [] };

  for (const part of meta.parts ?? [id]) {
    const bytes = await awaitedPart(source, from.id, part);
    const copied = await storeParts(destination, to.id, new Blob([bytes]));

    stored.parts.push(...copied.parts);
    stored.sha256.push(...copied.sha256);
  }

  const { type, size } = meta;

  return recordFile(to, stored, { type, name: newName ?? meta.name, size });
}

export async function localFile(
  book: Notebook,
  entry: Entry,
  url: string,
  waited?: Waited,
) {
  if (!LOCAL_FILE.test(url)) return "";
  const id = url.slice(12),
    meta = fileMeta(entry, id);

  if (!meta) return "";
  const type = isViewable(meta.type) ? meta.type : "application/octet-stream";

  return URL.createObjectURL(await fileBlob(book, entry, id, type, waited));
}

export function streamedFile(book: Notebook, entry: Entry, url: string) {
  if (!isTauri() || !LOCAL_FILE.test(url)) return "";
  const id = url.slice(12),
    type = fileMeta(entry, id)?.type ?? "";

  if (!PLAYABLE.test(type)) return "";

  return `${STREAM_ORIGIN}/${book.id}/${entry.id}/${id}?type=${type}`;
}

export function isPdf(entry: Entry, url: string, name: string) {
  if (!LOCAL_FILE.test(url)) return false;
  if (/\.pdf$/i.test(name)) return true;

  return fileMeta(entry, url.slice(12))?.type === "application/pdf";
}

export async function exportFile(
  book: Notebook,
  entry: Entry,
  id: string,
  name: string,
) {
  const meta = fileMeta(entry, id);
  const label = name || meta?.name || "Kladde";

  if (!isTauri()) {
    const type = meta?.type || "application/octet-stream";

    await download(label, await fileBlob(book, entry, id, type), type);

    return;
  }

  await book.flush();
  await command("export_file", {
    space: book.id,
    doc: entry.id,
    id,
    name: cleanName(label),
  });
}

export async function downloadFile(
  book: Notebook,
  entry: Entry,
  url: string,
  name: string,
) {
  if (LOCAL_FILE.test(url)) {
    await exportFile(book, entry, url.slice(12), name);

    return;
  }

  if (/^https?:\/\//i.test(url))
    window.open(url, "_blank", "noopener,noreferrer");
}
