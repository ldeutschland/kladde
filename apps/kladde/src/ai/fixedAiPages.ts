import type { Notebook } from "../notebook/notebook";

const SLOT_DIGITS = {
  root: "1",
  instructions: "2",
  template: "3",
  memory: "4",
  learned: "5",
} as const;

export type FixedSlot = keyof typeof SLOT_DIGITS;

export const FIXED_SLOTS = Object.keys(SLOT_DIGITS) as FixedSlot[];

const SORTS_BEFORE_RANDOM_IDS = "0000000";
const FIRST_GROUP_LENGTH = 8;
const NOTEBOOK_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

export function fixedAiId(notebook: string, slot: FixedSlot) {
  if (!NOTEBOOK_ID.test(notebook)) return null;

  return (
    SORTS_BEFORE_RANDOM_IDS +
    SLOT_DIGITS[slot] +
    notebook.slice(FIRST_GROUP_LENGTH)
  );
}

export function isFixedAiPage(book: Pick<Notebook, "id">, id: unknown) {
  return (
    typeof id === "string" &&
    FIXED_SLOTS.some((slot) => fixedAiId(book.id, slot) === id)
  );
}
