import { mayMove, treeParent, type Notebook } from "../notebook/notebook";
import { folderTrail } from "./drive";
import type { FolderIndex } from "./folderIndex";

export type Target = string | null;

export interface TargetRow {
  id: Target;
  name: string;
  depth: number;
  expandable: boolean;
  expanded: boolean;
  moving: boolean;
  place?: string;
}

interface Visit {
  id: string;
  name: string;
  depth: number;
  place: string;
}

const MAX_MATCHES = 50;
const PLACE_GLUE = " / ";

export function fitsInto(drive: Notebook, ids: string[], target: Target) {
  const pages = ids.flatMap((id) => drive.pages.get(id) ?? []);

  return (
    pages.length === ids.length &&
    pages.length > 0 &&
    pages.every((page) => mayMove(drive.pages, page.id, target)) &&
    pages.some((page) => treeParent(drive.pages, page) !== target)
  );
}

export function homeOf(drive: Notebook, ids: string[]): Target | undefined {
  const parents = new Set<Target>();

  for (const id of ids) {
    const page = drive.pages.get(id);

    if (page) parents.add(treeParent(drive.pages, page));
  }

  return parents.size === 1 ? [...parents][0] : undefined;
}

export function oneLevelUp(drive: Notebook, ids: string[]): Target | undefined {
  const home = homeOf(drive, ids);
  const page = home ? drive.pages.get(home) : undefined;

  return page ? treeParent(drive.pages, page) : undefined;
}

export function trailOf(drive: Notebook, folder: Target) {
  return folderTrail(drive, folder).map((page) => page.id);
}

function childVisits(
  index: FolderIndex,
  parent: Target,
  depth: number,
  place: string,
): Visit[] {
  return (index.get(parent) ?? []).map((folder) => ({
    id: folder.id,
    name: folder.name,
    depth,
    place,
  }));
}

function pushReversed(stack: Visit[], visits: Visit[]) {
  for (let at = visits.length - 1; at >= 0; at -= 1) stack.push(visits[at]);
}

const ROOT_ROW: TargetRow = {
  id: null,
  name: "",
  depth: 0,
  expandable: false,
  expanded: true,
  moving: false,
};

export function targetRows(
  index: FolderIndex,
  expanded: ReadonlySet<string>,
  moving: ReadonlySet<string>,
): TargetRow[] {
  const rows = [ROOT_ROW];
  const stack: Visit[] = [];

  pushReversed(stack, childVisits(index, null, 1, ""));

  for (let visit = stack.pop(); visit; visit = stack.pop()) {
    const blocked = moving.has(visit.id);
    const expandable = !blocked && (index.get(visit.id)?.length ?? 0) > 0;
    const open = expandable && expanded.has(visit.id);

    rows.push({
      id: visit.id,
      name: visit.name,
      depth: visit.depth,
      expandable,
      expanded: open,
      moving: blocked,
    });
    if (open)
      pushReversed(stack, childVisits(index, visit.id, visit.depth + 1, ""));
  }

  return rows;
}

function matchRow(visit: Visit): TargetRow {
  return {
    id: visit.id,
    name: visit.name,
    depth: 0,
    expandable: false,
    expanded: false,
    moving: false,
    place: visit.place,
  };
}

export function matchingRows(
  index: FolderIndex,
  filter: string,
  moving: ReadonlySet<string>,
  root: string,
): TargetRow[] {
  const wanted = filter.trim().toLocaleLowerCase();
  const rows: TargetRow[] = [];
  const stack: Visit[] = [];

  pushReversed(stack, childVisits(index, null, 1, root));

  for (let visit = stack.pop(); visit; visit = stack.pop()) {
    if (moving.has(visit.id)) continue;
    if (visit.name.toLocaleLowerCase().includes(wanted))
      rows.push(matchRow(visit));
    if (rows.length >= MAX_MATCHES) break;
    const place = visit.place + PLACE_GLUE + visit.name;

    pushReversed(stack, childVisits(index, visit.id, 1, place));
  }

  return rows;
}
