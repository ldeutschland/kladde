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
  withdrawn,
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

interface Made {
  id: string;
}

async function tracked<V>(
  drive: Notebook,
  ids: string[],
  work: () => Promise<V>,
) {
  const before = statesOf(drive, ids);
  const result = await work();
  const step = changesBetween(before, statesOf(drive, ids));

  remember(drive, step);

  return { result, step };
}

export async function recorded<V>(
  drive: Notebook,
  ids: string[],
  work: () => Promise<V>,
) {
  return (await tracked(drive, ids, work)).result;
}

export async function recordedStep(
  drive: Notebook,
  ids: string[],
  work: () => Promise<unknown>,
) {
  return (await tracked(drive, ids, work)).step;
}

async function trackedCreation<V extends Made | Made[]>(
  drive: Notebook,
  work: () => Promise<V>,
) {
  const result = await work();
  const made = [result].flat().map(({ id }) => id);
  const step = createdStep(statesOf(drive, made));

  remember(drive, step);

  return { result, step };
}

export async function recordedCreation<V extends Made | Made[]>(
  drive: Notebook,
  work: () => Promise<V>,
) {
  return (await trackedCreation(drive, work)).result;
}

export async function recordedCreationStep(
  drive: Notebook,
  work: () => Promise<Made | Made[]>,
) {
  return (await trackedCreation(drive, work)).step;
}

function reaches(drive: Notebook, page: Page, target: ItemState) {
  return (
    (page.parent ?? null) === target.parent ||
    mayMove(drive.pages, page.id, target.parent)
  );
}

function patchFor(page: Page, target: ItemState, reachable: boolean) {
  const patch: Partial<Pick<Page, "title" | "parent" | "aiExcluded">> = {};

  if (page.title !== target.title) patch.title = target.title;
  if ((page.parent ?? null) !== target.parent && reachable)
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
  const reachable = reaches(drive, page, target);
  const patch = patchFor(page, target, reachable);

  if (Object.keys(patch).length) await drive.change(page.id, patch);

  return reachable;
}

async function carried(
  drive: Notebook,
  step: Step,
  direction: Direction,
): Promise<UndoOutcome> {
  let all = true;

  for (const change of step)
    all = (await applied(drive, change, direction)) && all;
  await drive.flush();

  return all ? "done" : "changed";
}

export async function stepDrive(
  drive: Notebook,
  direction: Direction,
): Promise<UndoOutcome> {
  const next = taken(stackOf(drive), direction);

  if (!next) return "none";
  store(drive, next.stack);

  return carried(drive, next.step, direction);
}

export async function undoStep(
  drive: Notebook,
  step: Step,
): Promise<UndoOutcome> {
  const stack = withdrawn(stackOf(drive), step);

  if (!stack) return "none";
  store(drive, stack);

  return carried(drive, step, "undo");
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
