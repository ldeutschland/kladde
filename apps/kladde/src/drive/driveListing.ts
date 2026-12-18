import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { driveItem, type DriveItem } from "./drive";
import { groupItems, matchesFilters } from "./driveGroups";
import { sortedItems, type SortKey, type ViewSettings } from "./driveLayout";
import type { Section } from "./driveRows";
import { isFiltering, type DriveFilters } from "./searching";

export interface Listing {
  total: number;
  items: DriveItem[];
  sections: Section[];
  folderCounts: ReadonlyMap<string, number>;
}

function scanFolder(drive: Notebook, folder: string | null) {
  const children: DriveItem[] = [];
  const counts = new Map<string, number>();

  for (const page of drive.pages.values()) {
    if (page.archived) continue;
    const parent = treeParent(drive.pages, page);
    const item = parent === folder ? driveItem(page) : null;

    if (parent) counts.set(parent, (counts.get(parent) ?? 0) + 1);
    if (item) children.push(item);
  }

  return { children, counts };
}

export function driveListing(
  drive: Notebook,
  folder: string | null,
  view: ViewSettings,
  filters: DriveFilters,
  lang: string,
  t: T,
  now = new Date(),
): Listing {
  const { children, counts } = scanFolder(drive, folder);
  const sorted = sortedItems(children, view, lang);
  const shown = isFiltering(filters)
    ? sorted.filter((item) => matchesFilters(item, filters, now))
    : sorted;
  const { items, sections } = groupItems(shown, view.group, now.getTime(), t);

  return { total: children.length, items, sections, folderCounts: counts };
}

export function sortChoice(
  view: Pick<ViewSettings, "sort" | "descending">,
  sort: SortKey,
): Partial<ViewSettings> {
  return view.sort === sort ? { descending: !view.descending } : { sort };
}

export function shownBytes(items: DriveItem[]) {
  return items.reduce(
    (sum, item) => (item.kind === "file" ? sum + item.size : sum),
    0,
  );
}
