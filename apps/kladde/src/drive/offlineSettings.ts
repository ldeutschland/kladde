import { command } from "../platform/native";

export type OfflineMode = "all" | "marked";

export interface OfflineSettings {
  mode: OfflineMode;
  cache: number | null;
  cellular: boolean;
  lowData: boolean;
}

export interface OfflineUsage {
  offline: number;
  cached: number;
  budget: number | null;
}

const GB = 1_000_000_000;
const MIN_CACHE = 64 * 1024 * 1024;
const MAX_CACHE = 1024 ** 4;

export const CACHE_CHOICES = [1, 2, 5, 10, 25].map((size) => size * GB);

function bytes(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function checkedCache(value: unknown) {
  if (value === null) return null;
  const size = bytes(value);

  if (size === null) return undefined;
  if (size === 0) return 0;

  return size >= MIN_CACHE && size <= MAX_CACHE ? size : undefined;
}

export function checkedSettings(value: unknown): OfflineSettings | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const cache = checkedCache(raw.cache);

  if (raw.mode !== "all" && raw.mode !== "marked") return null;
  if (cache === undefined) return null;
  if (typeof raw.cellular !== "boolean") return null;
  if (typeof raw.low_data !== "boolean") return null;

  return {
    mode: raw.mode,
    cache,
    cellular: raw.cellular,
    lowData: raw.low_data,
  };
}

export function checkedUsage(value: unknown): OfflineUsage | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const offline = bytes(raw.offline);
  const cached = bytes(raw.cached);
  const budget = raw.budget === null ? null : bytes(raw.budget);

  if (offline === null || cached === null) return null;
  if (budget === null && raw.budget !== null) return null;

  return { offline, cached, budget };
}

export async function offlineSettings() {
  const settings = checkedSettings(
    await command<unknown>("drive_offline_settings"),
  );

  if (!settings) throw Error("Invalid offline settings");

  return settings;
}

export function saveOfflineSettings(settings: OfflineSettings) {
  const { lowData, ...rest } = settings;

  return command("drive_set_offline", {
    settings: { ...rest, low_data: lowData },
  });
}

export async function offlineUsage() {
  const usage = await command<unknown>("drive_offline_usage");

  return usage === null ? null : checkedUsage(usage);
}

export function clearDriveCache() {
  return command<number>("drive_clear_cache");
}
