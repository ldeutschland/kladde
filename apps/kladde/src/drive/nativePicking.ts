import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { FILE_ID, type StoredParts } from "../files/attachments";
import type { T } from "../locale/locale";
import { command } from "../platform/native";

export interface PickedFile {
  token: string;
  name: string;
  type: string;
  size: number;
  modified: number;
  folders: string[];
}

export interface Saved extends StoredParts {
  size: number;
}

const MAX_PICKED = 10_000;
const MAX_DEPTH = 32;
const MAX_NAME = 255;
const HASH = /^[0-9a-f]{64}$/;

export type PickSource = "files" | "folders" | "photos" | "scan";
export type NativePick = (target: string | null) => void;

const PLATFORM_SOURCES = new Map<string, PickSource[]>([
  ["macos", ["files", "folders"]],
  ["ios", ["files", "photos"]],
]);
const PICK_COMMANDS: Record<PickSource, [string, Record<string, boolean>]> = {
  files: ["drive_pick_files", { folders: false }],
  folders: ["drive_pick_files", { folders: true }],
  photos: ["drive_pick_photos", {}],
  scan: ["drive_scan_document", {}],
};
const NO_SOURCES: PickSource[] = [];

let sources: Promise<PickSource[]> | null = null;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function isName(value: unknown): value is string {
  return (
    typeof value === "string" &&
    value.trim() !== "" &&
    [...value].length <= MAX_NAME
  );
}

function checkedFolders(value: unknown) {
  if (!Array.isArray(value) || value.length > MAX_DEPTH) return null;

  return value.every(isName) ? (value as string[]) : null;
}

function checkedOne(value: unknown): PickedFile | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const size = count(raw.size);
  const modified = count(raw.modified);
  const folders = checkedFolders(raw.folders);

  if (typeof raw.token !== "string" || !FILE_ID.test(raw.token)) return null;
  if (!isName(raw.name) || typeof raw.type !== "string") return null;
  if (size === null || modified === null || !folders) return null;

  return {
    token: raw.token,
    name: raw.name,
    type: raw.type,
    size,
    modified,
    folders,
  };
}

export function checkedPicked(value: unknown): PickedFile[] {
  if (!Array.isArray(value)) return [];

  return value.slice(0, MAX_PICKED).flatMap((item) => checkedOne(item) ?? []);
}

export function checkedSaved(value: unknown): Saved | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const size = count(raw.size);
  const { parts, sha256 } = raw;

  if (size === null || !Array.isArray(parts) || !Array.isArray(sha256))
    return null;
  if (!parts.length || parts.length !== sha256.length) return null;
  if (!parts.every((id) => typeof id === "string" && FILE_ID.test(id)))
    return null;
  if (!sha256.every((hash) => typeof hash === "string" && HASH.test(hash)))
    return null;

  return { parts, sha256, size };
}

async function findSources() {
  const name = await command<unknown>("platform");
  const found = (typeof name === "string" && PLATFORM_SOURCES.get(name)) || [];

  if (name !== "ios") return found;
  const scan = await command<unknown>("drive_can_scan").catch(() => false);

  return scan === true ? [...found, "scan" as const] : found;
}

export function nativeSources() {
  if (!isTauri()) return Promise.resolve(NO_SOURCES);
  sources ??= findSources().catch(() => NO_SOURCES);

  return sources;
}

export function useNativeSources() {
  const [found, setFound] = useState(NO_SOURCES);

  useEffect(() => {
    let live = true;

    void nativeSources().then((next) => live && setFound(next));

    return () => {
      live = false;
    };
  }, []);

  return found;
}

export function checkedPicks(value: unknown) {
  const raw = (value ?? {}) as Record<string, unknown>;

  return { files: checkedPicked(raw.files), missed: count(raw.missed) ?? 0 };
}

export function missedPicks(missed: number, t: T) {
  return Error(t("drivePickMissed").replace("{count}", String(missed)));
}

export async function pickNative(source: PickSource) {
  const [name, args] = PICK_COMMANDS[source];

  return checkedPicks(await command<unknown>(name, args));
}

export async function importPickedFile(
  token: string,
  space: string,
  doc: string,
  base: string | null = null,
) {
  const saved = checkedSaved(
    await command<unknown>("drive_import", {
      token,
      space,
      doc,
      ...(base ? { base } : {}),
    }),
  );

  if (!saved) throw Error("Invalid file");

  return saved;
}

export function discardPicked(tokens: string[]) {
  if (!tokens.length) return Promise.resolve();

  return command("drive_discard_picked", { tokens }).then(() => undefined);
}
