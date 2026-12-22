import type { Page } from "../notebook/notebook";

export type PinState = "direct" | "inherited" | null;

const MAX_DEPTH = 64;
const MAX_PINS = 10_000;
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

export function checkedPins(value: unknown): Set<string> {
  if (!Array.isArray(value)) return new Set();

  return new Set(
    value
      .slice(0, MAX_PINS)
      .filter((id): id is string => typeof id === "string" && ID.test(id)),
  );
}

export type PageLookup = Pick<ReadonlyMap<string, Page>, "get">;

export function pinOf(
  pages: PageLookup,
  pins: ReadonlySet<string>,
  id: string,
): PinState {
  if (pins.has(id)) return "direct";
  let parent = pages.get(id)?.parent ?? null;

  for (let depth = 0; parent && depth < MAX_DEPTH; depth += 1) {
    const folder = pages.get(parent);

    if (!folder || folder.archived) return null;
    if (pins.has(parent)) return "inherited";
    parent = folder.parent;
  }

  return null;
}
