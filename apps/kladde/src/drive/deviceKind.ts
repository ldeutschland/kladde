import { command } from "../platform/native";
import type { DeviceKind } from "./revisions";

const PLATFORM_KINDS = new Map<unknown, DeviceKind>([
  ["macos", "mac"],
  ["ios", "iphone"],
]);

let found: Promise<DeviceKind> | null = null;

export function deviceKind() {
  found ??= command<unknown>("platform").then(
    (name) => PLATFORM_KINDS.get(name) ?? "web",
    () => "web" as const,
  );

  return found;
}
