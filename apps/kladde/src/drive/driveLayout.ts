import { recallOnDevice, rememberOnDevice } from "../platform/deviceMemory";
import type { DriveItem } from "./drive";
import { extensionOf, kindRank } from "./driveKinds";

export const LAYOUTS = ["list", "grid"] as const;
export const SORT_KEYS = ["name", "kind", "modified", "size"] as const;
export const GROUP_KEYS = ["none", "kind", "date"] as const;

export type Layout = (typeof LAYOUTS)[number];
export type SortKey = (typeof SORT_KEYS)[number];
export type GroupKey = (typeof GROUP_KEYS)[number];

export interface ViewSettings {
  layout: Layout;
  sort: SortKey;
  descending: boolean;
  large: boolean;
  group: GroupKey;
  tree: boolean;
}

export const DEFAULT_VIEW: ViewSettings = {
  layout: "list",
  sort: "name",
  descending: false,
  large: false,
  group: "none",
  tree: true,
};

const VIEW_STORE = "kladde.drive.view";
const VIEW_KEY = "view";
const MAX_STORED_LENGTH = 200;

function oneOf<V extends string>(choices: readonly V[], value: unknown) {
  return choices.find((choice) => choice === value);
}

export function parsedView(raw: unknown): ViewSettings {
  if (typeof raw !== "string" || raw.length > MAX_STORED_LENGTH)
    return DEFAULT_VIEW;

  try {
    const stored: unknown = JSON.parse(raw);
    const view = (stored ?? {}) as Partial<Record<keyof ViewSettings, unknown>>;

    return {
      layout: oneOf(LAYOUTS, view.layout) ?? DEFAULT_VIEW.layout,
      sort: oneOf(SORT_KEYS, view.sort) ?? DEFAULT_VIEW.sort,
      descending: view.descending === true,
      large: view.large === true,
      group: oneOf(GROUP_KEYS, view.group) ?? DEFAULT_VIEW.group,
      tree: view.tree !== false,
    };
  } catch {
    return DEFAULT_VIEW;
  }
}

export function recalledView() {
  return parsedView(recallOnDevice(VIEW_STORE, VIEW_KEY));
}

export function rememberView(view: ViewSettings) {
  rememberOnDevice(VIEW_STORE, VIEW_KEY, JSON.stringify(view));
}

function byKey(sort: SortKey, collator: Intl.Collator) {
  const compare = {
    name: () => 0,
    modified: (a: DriveItem, b: DriveItem) => a.modified - b.modified,
    size: (a: DriveItem, b: DriveItem) => a.size - b.size,
    kind: (a: DriveItem, b: DriveItem) =>
      kindRank(a) - kindRank(b) ||
      collator.compare(extensionOf(a.name), extensionOf(b.name)),
  };

  return compare[sort];
}

export function sortedItems(
  items: DriveItem[],
  view: Pick<ViewSettings, "sort" | "descending">,
  lang: string,
) {
  const collator = new Intl.Collator(lang, {
    numeric: true,
    sensitivity: "base",
  });
  const compare = byKey(view.sort, collator);
  const direction = view.descending ? -1 : 1;

  return [...items].sort(
    (a, b) =>
      Number(b.kind === "folder") - Number(a.kind === "folder") ||
      direction *
        (compare(a, b) ||
          collator.compare(a.name, b.name) ||
          a.id.localeCompare(b.id)),
  );
}

export function jumpTarget(names: string[], typed: string, lang: string) {
  const wanted = typed.normalize("NFC").toLocaleLowerCase(lang);

  if (!wanted.trim()) return -1;

  return names.findIndex((name) =>
    name.normalize("NFC").toLocaleLowerCase(lang).startsWith(wanted),
  );
}
