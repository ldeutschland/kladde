import { command } from "../platform/native";

export interface FinderStatus {
  available: boolean;
  enabled: boolean;
  allowed: boolean;
}

export function checkedFinderStatus(value: unknown): FinderStatus | null {
  if (!value || typeof value !== "object") return null;
  const { available, enabled, allowed } = value as Record<string, unknown>;

  if (typeof available !== "boolean" || typeof enabled !== "boolean")
    return null;

  return { available, enabled, allowed: allowed !== false };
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

export function openFinderSettings() {
  return command<void>("drive_finder_open_settings");
}
