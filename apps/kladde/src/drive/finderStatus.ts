import { command } from "../platform/native";

export interface FinderStatus {
  available: boolean;
  enabled: boolean;
  allowed: boolean;
  evictDays: number;
}

export const EVICT_DAYS = [0, 7, 30, 90] as const;
const DEFAULT_EVICT_DAYS = 30;

function checkedDays(value: unknown) {
  return EVICT_DAYS.find((days) => days === value) ?? DEFAULT_EVICT_DAYS;
}

export function checkedFinderStatus(value: unknown): FinderStatus | null {
  if (!value || typeof value !== "object") return null;
  const { available, enabled, allowed, evictDays } = value as Record<
    string,
    unknown
  >;

  if (typeof available !== "boolean" || typeof enabled !== "boolean")
    return null;

  return {
    available,
    enabled,
    allowed: allowed !== false,
    evictDays: checkedDays(evictDays),
  };
}

export async function finderStatus() {
  return checkedFinderStatus(await command<unknown>("drive_finder_status"));
}

export function setFinder(enabled: boolean) {
  return command<void>("drive_finder_set", { enabled });
}

export function revealInFinder() {
  return command<void>("drive_finder_reveal");
}

export function setFinderEviction(days: number) {
  return command<void>("drive_finder_set_eviction", { days });
}

export function openFinderSettings() {
  return command<void>("drive_finder_open_settings");
}
