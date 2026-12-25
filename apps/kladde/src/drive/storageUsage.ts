import type { Notebook } from "../notebook/notebook";
import { command } from "../platform/native";

export interface ServerUsage {
  used: number;
  quota: number | null;
  drive: number;
}

export interface DriveStorage {
  stored: number;
  waiting: number;
  signedIn: boolean;
  icloud: boolean;
  server: ServerUsage | null;
}

function bytes(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function checkedServer(value: unknown): ServerUsage | null {
  if (!value || typeof value !== "object") return null;
  const { used, quota, drive } = value as Record<string, unknown>;
  const usage = {
    used: bytes(used),
    quota: quota === null ? null : bytes(quota),
    drive: bytes(drive),
  };

  if (usage.used === null || usage.drive === null) return null;
  if (quota !== null && !usage.quota) return null;

  return { used: usage.used, quota: usage.quota, drive: usage.drive };
}

export function checkedStorage(value: unknown): DriveStorage | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const stored = bytes(raw.stored);
  const waiting = bytes(raw.waiting);

  if (stored === null || waiting === null || waiting > stored) return null;

  return {
    stored,
    waiting,
    signedIn: raw.signed_in === true,
    icloud: raw.icloud === true,
    server: raw.signed_in === true ? checkedServer(raw.server) : null,
  };
}

export async function driveStorage(localOnly = false) {
  return checkedStorage(await command<unknown>("drive_storage", { localOnly }));
}

export function trashedBytes(drive: Notebook) {
  return [...drive.pages.values()].reduce(
    (sum, page) =>
      page.kind === "file" && page.archived && bytes(page.size) !== null
        ? sum + (page.size as number)
        : sum,
    0,
  );
}
