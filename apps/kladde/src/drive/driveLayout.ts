import { recallOnDevice, rememberOnDevice } from "../platform/deviceMemory";
import type { DriveItem } from "./drive";

export const LAYOUTS = ["list", "grid"] as const;
export const SORT_KEYS = ["name", "modified", "size", "kind"] as const;

export type Layout = (typeof LAYOUTS)[number];
export type SortKey = (typeof SORT_KEYS)[number];

export interface ViewSettings {
  layout: Layout;
  sort: SortKey;
  descending: boolean;
  large: boolean;
}

export const DEFAULT_VIEW: ViewSettings = {
  layout: "list",
  sort: "name",
  descending: false,
  large: false,
};

const VIEW_STORE = "kladde.drive.view";
const VIEW_KEY = "view";
const MAX_STORED_LENGTH = 200;
const EXTENSION = /\.([^.]{1,10})$/;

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

export function extensionOf(name: string) {
  return EXTENSION.exec(name)?.[1].toLowerCase() ?? "";
}

function byKey(sort: SortKey, collator: Intl.Collator) {
  const compare = {
    name: () => 0,
    modified: (a: DriveItem, b: DriveItem) => a.modified - b.modified,
    size: (a: DriveItem, b: DriveItem) => a.size - b.size,
    kind: (a: DriveItem, b: DriveItem) =>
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

const STEPS: Record<string, (columns: number) => number> = {
  ArrowDown: (columns) => columns,
  ArrowUp: (columns) => -columns,
  ArrowRight: () => 1,
  ArrowLeft: () => -1,
};

export function stepped(
  index: number,
  key: string,
  layout: Layout,
  columns: number,
  count: number,
) {
  const sideways = key === "ArrowLeft" || key === "ArrowRight";
  const step = STEPS[key];

  if (!step || !count || (sideways && layout !== "grid")) return null;
  if (index < 0) return 0;
  const next = index + step(layout === "grid" ? Math.max(1, columns) : 1);

  return next >= 0 && next < count ? next : index;
}

const OVERSCAN_ROWS = 8;

export interface RowSpan {
  first: number;
  last: number;
}

export function visibleRows(
  top: number,
  height: number,
  rowHeight: number,
  rows: number,
): RowSpan {
  if (rowHeight <= 0) return { first: 0, last: rows };
  const last = Math.min(
    rows,
    Math.ceil((top + height) / rowHeight) + OVERSCAN_ROWS,
  );
  const first = Math.max(0, Math.floor(top / rowHeight) - OVERSCAN_ROWS);

  return { first: Math.min(first, last), last: Math.max(last, 0) };
}

export function rowsInList(span: RowSpan, rows: number): RowSpan {
  const first = Math.max(0, Math.min(span.first, rows - OVERSCAN_ROWS));

  return { first, last: Math.min(rows, Math.max(span.last, first + 1)) };
}

export function jumpTarget(names: string[], typed: string, lang: string) {
  const wanted = typed.normalize("NFC").toLocaleLowerCase(lang);

  if (!wanted.trim()) return -1;

  return names.findIndex((name) =>
    name.normalize("NFC").toLocaleLowerCase(lang).startsWith(wanted),
  );
}
