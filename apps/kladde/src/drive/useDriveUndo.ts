import { useSyncExternalStore } from "react";
import { mayMove, type Notebook, type Page } from "../notebook/notebook";
import {
  EMPTY_STACK,
  changesBetween,
  createdStep,
  itemState,
  pushed,
  sameState,
  taken,
  targetOf,
  type Change,
  type Direction,
  type ItemState,
  type Step,
  type UndoStack,
} from "./driveUndo";

export type UndoOutcome = "none" | "done" | "changed";

const stacks = new Map<string, UndoStack>();
const watchers = new Set<() => void>();

function stackOf(drive: Notebook) {
  return stacks.get(drive.id) ?? EMPTY_STACK;
}

function store(drive: Notebook, stack: UndoStack) {
  stacks.set(drive.id, stack);
  for (const watcher of watchers) watcher();
}

function statesOf(drive: Notebook, ids: Iterable<string>) {
  const states = new Map<string, ItemState>();

  for (const id of ids) {
    const page = drive.pages.get(id);

    if (page) states.set(id, itemState(page));
  }

  return states;
}

export function remember(drive: Notebook, step: Step) {
  store(drive, pushed(stackOf(drive), step));
}

export async function recorded<V>(
  drive: Notebook,
  ids: string[],
  work: () => Promise<V>,
) {
  const before = statesOf(drive, ids);
  const result = await work();

  remember(drive, changesBetween(before, statesOf(drive, ids)));

  return result;
}

export async function recordedCreation<V>(
  drive: Notebook,
  work: () => Promise<V>,
) {
  const known = new Set(drive.pages.keys());
  const result = await work();
  const created = [...drive.pages.keys()].filter((id) => !known.has(id));

  remember(drive, createdStep(statesOf(drive, created)));

  return result;
}

function patchFor(drive: Notebook, page: Page, target: ItemState) {
  const patch: Partial<Pick<Page, "title" | "parent" | "aiExcluded">> = {};
  const movable = mayMove(drive.pages, page.id, target.parent);

  if (page.title !== target.title) patch.title = target.title;
  if ((page.parent ?? null) !== target.parent && movable)
    patch.parent = target.parent;
  if ((page.aiExcluded === true) !== target.aiExcluded)
    patch.aiExcluded = target.aiExcluded;

  return patch;
}

async function applied(drive: Notebook, change: Change, direction: Direction) {
  const page = drive.pages.get(change.id);
  const { expected, target } = targetOf(change, direction);

  if (!page || !sameState(itemState(page), expected)) return false;
  if (target.trashed !== expected.trashed)
    await drive.trashBranch(page.id, target.trashed ? Date.now() : null);
  const patch = patchFor(drive, page, target);

  if (Object.keys(patch).length) await drive.change(page.id, patch);

  return true;
}

export async function stepDrive(
  drive: Notebook,
  direction: Direction,
): Promise<UndoOutcome> {
  const next = taken(stackOf(drive), direction);

  if (!next) return "none";
  store(drive, next.stack);
  let all = true;

  for (const change of next.step)
    all = (await applied(drive, change, direction)) && all;
  await drive.flush();

  return all ? "done" : "changed";
}

export function useDriveUndo(drive: Notebook) {
  const stack = useSyncExternalStore(
    (watcher) => {
      watchers.add(watcher);

      return () => watchers.delete(watcher);
    },
    () => stackOf(drive),
  );

  return {
    canUndo: stack.undo.length > 0,
    canRedo: stack.redo.length > 0,
    undo: () => stepDrive(drive, "undo"),
    redo: () => stepDrive(drive, "redo"),
  };
}
