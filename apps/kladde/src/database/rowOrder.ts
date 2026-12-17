import type * as Y from "yjs";
import type { Entry } from "../notebook/notebook";

const ROW_ORDER = "row_order";
const versions = new WeakMap<Y.Array<string>, number>();

export interface Placement {
  before: string | null;
  after: string | null;
}

export function rowOrder(db: Entry) {
  return db.doc.getArray<string>(ROW_ORDER);
}

export function orderVersion(list: Y.Array<string>) {
  const known = versions.get(list);

  if (known !== undefined) return known;
  versions.set(list, 0);
  list.observe(() => versions.set(list, (versions.get(list) ?? 0) + 1));

  return 0;
}

function appendMissing(list: Y.Array<string>, shown: string[]) {
  const listed = new Set(list.toArray());
  const missing = shown.filter((id) => !listed.has(id));

  if (missing.length) list.push(missing);
}

function dropEvery(list: Y.Array<string>, id: string) {
  const ids = list.toArray();

  for (let index = ids.length - 1; index >= 0; index--)
    if (ids[index] === id) list.delete(index, 1);
}

function insertionIndex(ids: string[], id: string, place: Placement) {
  const before =
    place.before && place.before !== id ? ids.indexOf(place.before) : -1;

  if (before >= 0) return before;
  const after =
    place.after && place.after !== id ? ids.indexOf(place.after) : -1;

  return after >= 0 ? after + 1 : ids.length;
}

export function placeRow(
  db: Entry,
  id: string,
  place: Placement,
  shown: string[],
) {
  const list = rowOrder(db);

  db.doc.transact(() => {
    appendMissing(list, shown);
    dropEvery(list, id);
    list.insert(insertionIndex(list.toArray(), id, place), [id]);
  });
}

export function orderLike(db: Entry, shown: string[]) {
  const list = rowOrder(db);
  const first = [...new Set(shown)];
  const leading = new Set(first);
  const rest = [...new Set(list.toArray())].filter(
    (id) => typeof id === "string" && !leading.has(id),
  );

  db.doc.transact(() => {
    list.delete(0, list.length);
    list.insert(0, [...first, ...rest]);
  });
}
