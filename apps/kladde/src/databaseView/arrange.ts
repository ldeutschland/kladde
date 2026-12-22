import type { Entry, Notebook } from "../notebook/notebook";
import type { T } from "../locale/locale";
import { splitList } from "../database/compute";
import { fields, groupFieldId } from "../database/fields";
import { type Field, type Row, type View } from "../database/types";

const ROW_HEIGHT = 36;
const CARD_HEIGHT = 180;
const COLUMN_LIMIT = 1000;

export type Item = Row | string;

export function itemKey(item: Item) {
  return typeof item === "string" ? "group:" + item : item.id;
}

function visibleFields(db: Entry, active: View, schema: Field[]) {
  if (!active.visible) return schema;

  return active.visible
    .map((id) => fields(db).get(id))
    .filter((f): f is Field => !!f);
}

function listsGroups(active: View) {
  return (
    active.type !== "gallery" &&
    !!active.group &&
    active.type !== "board" &&
    active.type !== "calendar"
  );
}

export function groupValue(row: Row, field: Field | undefined) {
  const value = (field && row.values[field.id]) ?? "";

  return field?.type === "checkbox" ? String(value === "true") : value;
}

function groupValues(field: Field | undefined) {
  return field?.type === "checkbox"
    ? ["false", "true"]
    : ["", ...(field?.options ?? [])];
}

export function groupLabel(
  value: string,
  field: Field | undefined,
  book: Notebook,
  t: T,
) {
  if (field?.type === "checkbox")
    return t(value === "true" ? "checked" : "unchecked");
  if (!value) return t("emptyGroup");
  if (field?.type !== "relation") return value;

  return splitList(value)
    .map((id) => book.pages.get(id)?.title || "…")
    .join(", ");
}

export function arrangeRows(
  db: Entry,
  active: View,
  schema: Field[],
  result: Row[],
  mobile: boolean,
) {
  const visible = visibleFields(db, active, schema);
  const group = groupFieldId(active, schema);
  const groupField = fields(db).get(group);
  const grouped = Map.groupBy(result, (r) => {
    const value = groupValue(r, groupField);

    return active.type === "calendar" ? value.split("/")[0] : value;
  });
  const gallery = active.type === "gallery";
  const columns = gallery ? (mobile ? 2 : 3) : 1;
  const items: Item[] = listsGroups(active)
    ? Array.from(grouped, ([k, rows]) => [k, ...rows]).flat()
    : result;

  return {
    visible,
    shown: visible.map((f) => f.id),
    group,
    groupField,
    grouped,
    gallery,
    columns,
    items,
  };
}

export type Arranged = ReturnType<typeof arrangeRows>;

export function boardColumns(arranged: Arranged, saved: unknown) {
  const labels = new Set([
    ...groupValues(arranged.groupField),
    ...arranged.grouped.keys(),
  ]);
  const chosen = Array.isArray(saved)
    ? saved
        .slice(0, COLUMN_LIMIT)
        .filter(
          (label): label is string =>
            typeof label === "string" && labels.has(label),
        )
    : [];

  return [...new Set([...chosen, ...labels])];
}

export function layoutKey(active: View, arranged: Arranged) {
  return [
    active.id,
    active.type,
    !!active.wrap,
    arranged.shown.join(","),
    JSON.stringify(active.widths),
    arranged.columns,
  ].join("|");
}

function rowWindow(sizes: number[], offset: number) {
  let start = 0;
  let top = 0;

  while (start < sizes.length - 1 && top + sizes[start] <= offset) {
    top += sizes[start];
    start++;
  }

  const total = sizes.reduce((sum, size) => sum + size, 0);

  return { start, top, total };
}

export function visibleWindow(
  arranged: Arranged,
  heights: Map<string, number>,
  offset: number,
) {
  const { gallery, columns, items } = arranged;
  const sizes = gallery
    ? Array.from(
        { length: Math.ceil(items.length / columns) },
        () => CARD_HEIGHT,
      )
    : items.map((item) => heights.get(itemKey(item)) ?? ROW_HEIGHT);
  const span = rowWindow(sizes, offset);

  return { ...span, first: span.start * columns };
}

export type RowSpan = ReturnType<typeof visibleWindow>;
