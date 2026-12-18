import type { Page } from "../notebook/notebook";

export const MAX_UNDO_STEPS = 50;

export interface ItemState {
  title: string;
  parent: string | null;
  trashed: boolean;
  aiExcluded: boolean;
}

export interface Change {
  id: string;
  before: ItemState;
  after: ItemState;
}

export type Step = Change[];

export interface UndoStack {
  undo: Step[];
  redo: Step[];
}

export type Direction = "undo" | "redo";

export const EMPTY_STACK: UndoStack = { undo: [], redo: [] };

export function itemState(page: Page): ItemState {
  return {
    title: page.title,
    parent: page.parent ?? null,
    trashed: Boolean(page.archived),
    aiExcluded: page.aiExcluded === true,
  };
}

export function sameState(a: ItemState, b: ItemState) {
  return (
    a.title === b.title &&
    a.parent === b.parent &&
    a.trashed === b.trashed &&
    a.aiExcluded === b.aiExcluded
  );
}

export function changesBetween(
  before: ReadonlyMap<string, ItemState>,
  after: ReadonlyMap<string, ItemState>,
): Step {
  return [...before].flatMap(([id, was]) => {
    const now = after.get(id);

    return now && !sameState(was, now) ? [{ id, before: was, after: now }] : [];
  });
}

export function createdStep(created: ReadonlyMap<string, ItemState>): Step {
  return [...created].map(([id, now]) => ({
    id,
    before: { ...now, trashed: true },
    after: now,
  }));
}

export function pushed(stack: UndoStack, step: Step): UndoStack {
  if (!step.length) return stack;

  return { undo: [...stack.undo, step].slice(-MAX_UNDO_STEPS), redo: [] };
}

export function taken(stack: UndoStack, direction: Direction) {
  const from = stack[direction];
  const step = from.at(-1);

  if (!step) return null;
  const other: Direction = direction === "undo" ? "redo" : "undo";
  const rest = { ...stack, [direction]: from.slice(0, -1) };

  return {
    step,
    stack: {
      ...rest,
      [other]: [...stack[other], step].slice(-MAX_UNDO_STEPS),
    } as UndoStack,
  };
}

export function withdrawn(stack: UndoStack, step: Step): UndoStack | null {
  if (!stack.undo.includes(step)) return null;

  return {
    undo: stack.undo.filter((kept) => kept !== step),
    redo: [...stack.redo, step].slice(-MAX_UNDO_STEPS),
  };
}

export function targetOf(change: Change, direction: Direction) {
  return direction === "undo"
    ? { expected: change.after, target: change.before }
    : { expected: change.before, target: change.after };
}
