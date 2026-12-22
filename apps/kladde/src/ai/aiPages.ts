import { clippedText } from "../notebook/clippedText";
import { markdown, writeMarkdown } from "../notebook/content";
import { withLinksHidden } from "../editor/pageLinkSpec";
import { command } from "../platform/native";
import {
  mayMove,
  type Entry,
  type Notebook,
  type Page,
} from "../notebook/notebook";
import type { T, Word } from "../locale/locale";
import { fixedAiId, isFixedAiPage, type FixedSlot } from "./fixedAiPages";

export const AI_ROLES = ["instructions", "template", "memory"] as const;
export type AiRole = (typeof AI_ROLES)[number];

export interface ContextPage {
  id: string;
  title: string;
  text: string;
  truncated: boolean;
}

export const ROLE_LABELS = {
  instructions: "aiInstructions",
  template: "aiTemplates",
  memory: "aiMemories",
} as const satisfies Record<AiRole, Word>;

export const ROLE_HINTS = {
  instructions: "aiInstructionsHint",
  template: "aiTemplatesHint",
  memory: "aiMemoriesHint",
} as const satisfies Record<AiRole, Word>;

export const ROLE_BUDGETS: Record<AiRole, number> = {
  instructions: 8000,
  template: 8000,
  memory: 6000,
};

const ROLE_PAGE_LIMIT = 10;
const ROOT_KEY = "aiRoot";
const FOLDER_PREFIX = "aiFolder:";
const TREE_PREFIX = "aiTree:";
const MIGRATED_PREFIX = "aiMigrated:";
const ROOT_SLOT = "root";
const MEMORY_PAGE_KEY = "aiMemoryPage";
const MEMORY_AUTO_KEY = "aiMemoryAuto";
const LEGACY_TEMPLATES_KEY = "agentTemplates";
const ROOT_ICON = "✨";
const ROLE_KINDS: Page["kind"][] = ["page", "row"];
const TREE_SLOTS = [ROOT_SLOT, ...AI_ROLES] as const;

type Slot = (typeof TREE_SLOTS)[number];
type AiTree = Record<Slot, string>;

function isRole(value: unknown): value is AiRole {
  return (AI_ROLES as readonly unknown[]).includes(value);
}

function explicitRole(page: Page): AiRole | null {
  return isRole(page.ai) ? page.ai : null;
}

function slotOf(book: Notebook, id: string): Slot | null {
  const slot = book.settings.get(TREE_PREFIX + id);

  return slot === ROOT_SLOT || isRole(slot) ? slot : null;
}

function pointerKey(slot: Slot) {
  return slot === ROOT_SLOT ? ROOT_KEY : FOLDER_PREFIX + slot;
}

function legacyFolderRole(book: Notebook, parent: string) {
  const slot = slotOf(book, parent);

  if (isRole(slot)) return slot;

  return (
    AI_ROLES.find((role) => book.settings.get(pointerKey(role)) === parent) ??
    null
  );
}

function folderRole(book: Notebook, parent: string | null) {
  if (!parent) return null;
  const fixed = AI_ROLES.find((role) => fixedAiId(book.id, role) === parent);

  return fixed ?? legacyFolderRole(book, parent);
}

export function pageRole(book: Notebook, page: Page | undefined) {
  if (!page || !ROLE_KINDS.includes(page.kind)) return null;
  if (page.ai !== undefined) return explicitRole(page);

  return folderRole(book, page.parent);
}

function livePage(book: Notebook, id: unknown) {
  if (typeof id !== "string" || !id) return undefined;
  const page = book.pages.get(id);

  return page && !page.archived && page.kind === "page" ? page : undefined;
}

function slotIds(book: Notebook, slot: Slot) {
  const registered = [...book.settings.keys()]
    .filter((key) => key.startsWith(TREE_PREFIX))
    .map((key) => key.slice(TREE_PREFIX.length))
    .filter((id) => slotOf(book, id) === slot);

  return [
    ...new Set<unknown>([...registered, book.settings.get(pointerKey(slot))]),
  ];
}

function slotPages(book: Notebook, slot: Slot) {
  return slotIds(book, slot).flatMap((id) => livePage(book, id) ?? []);
}

function firstById(pages: Page[]) {
  return pages.map((page) => page.id).sort()[0];
}

function legacyRootId(book: Notebook) {
  const pointed = livePage(book, book.settings.get(ROOT_KEY));

  return pointed?.id ?? firstById(slotPages(book, ROOT_SLOT)) ?? null;
}

export function aiRootId(book: Notebook) {
  return (
    livePage(book, fixedAiId(book.id, ROOT_SLOT))?.id ?? legacyRootId(book)
  );
}

type PageLookup = { get: (id: string) => Page | undefined };

export function exclusionSource(pages: PageLookup, id: unknown) {
  if (typeof id !== "string" || !id) return undefined;
  const seen = new Set<string>();
  let page = pages.get(id);

  while (page && !seen.has(page.id)) {
    if (page.aiExcluded) return page;
    seen.add(page.id);
    page = page.parent ? pages.get(page.parent) : undefined;
  }

  return undefined;
}

export function aiExcluded(book: Notebook, id: unknown) {
  return !!exclusionSource(book.pages, id);
}

function checker(pages: PageLookup, unknownIsExcluded: boolean) {
  const known = new Map<string, boolean>();

  return (id: unknown) => {
    if (typeof id !== "string" || !id) return false;
    const path = new Set<string>();
    let excluded = false;
    let next: string | null = id;

    while (next && !path.has(next)) {
      const settled = known.get(next);

      if (settled !== undefined) {
        excluded = settled;
        break;
      }

      const page = pages.get(next);

      if (!page) {
        excluded = unknownIsExcluded;
        break;
      }

      path.add(next);

      if (page.aiExcluded) {
        excluded = true;
        break;
      }

      next = page.parent;
    }

    for (const key of path) known.set(key, excluded);

    return excluded;
  };
}

export function exclusionChecker(pages: PageLookup) {
  return checker(pages, false);
}

export function sharingChecker(pages: PageLookup) {
  return checker(pages, true);
}

export function markdownForAi(entry: Entry, hidden: (id: unknown) => boolean) {
  return withLinksHidden(hidden, () => markdown(entry));
}

const MAX_DEPTH = 100;

function inAiTree(book: Notebook, id: string, root: string | null) {
  return id === root || isFixedAiPage(book, id) || !!slotOf(book, id);
}

export function aiProtected(book: Notebook, id: unknown) {
  if (typeof id !== "string" || !id) return false;
  const root = aiRootId(book);
  let page = book.pages.get(id);

  if (pageRole(book, page)) return true;

  for (let depth = 0; page && depth < MAX_DEPTH; depth++) {
    if (inAiTree(book, page.id, root)) return true;
    page = page.parent ? book.pages.get(page.parent) : undefined;
  }

  return false;
}

export function rolePages(book: Notebook, role: AiRole) {
  const excluded = exclusionChecker(book.pages);

  return [...book.pages.values()]
    .filter((p) => !p.archived && pageRole(book, p) === role && !excluded(p.id))
    .sort((a, b) => book.editedAt(b) - book.editedAt(a));
}

function claim(book: Notebook, id: string, slot: Slot) {
  const { settings } = book;

  if (settings.get(TREE_PREFIX + id) !== slot)
    settings.set(TREE_PREFIX + id, slot);
  if (settings.get(pointerKey(slot)) !== id) settings.set(pointerKey(slot), id);
}

function liveChildren(book: Notebook, parent: string) {
  return [...book.pages.values()].filter(
    (page) => page.parent === parent && !page.archived,
  );
}

async function mergeInto(book: Notebook, from: string, into: string) {
  const children = liveChildren(book, from);
  const movable = children.filter((c) => mayMove(book.pages, c.id, into));
  const keptOut = aiExcluded(book, from) && !aiExcluded(book, into);
  const patch = keptOut ? { parent: into, aiExcluded: true } : { parent: into };

  for (const child of movable) await book.change(child.id, patch);
  if (movable.length < children.length || !awaitsMigration(book, from)) return;
  book.settings.set(MIGRATED_PREFIX + from, true);
  if (!(await hasOwnText(book, from)))
    await book.change(from, { archived: Date.now() });
}

function awaitsMigration(book: Notebook, id: string) {
  return (
    !book.pages.get(id)?.archived &&
    book.settings.get(MIGRATED_PREFIX + id) === undefined
  );
}

async function hasOwnText(book: Notebook, id: string) {
  const entry = await book.load(id).catch(() => null);

  return !entry || markdown(entry).trim() !== "";
}

function requireFixedId(book: Notebook, slot: FixedSlot) {
  const id = fixedAiId(book.id, slot);

  if (!id) throw Error("AI pages unavailable");

  return id;
}

function fixedTree(book: Notebook) {
  return Object.fromEntries(
    TREE_SLOTS.map((slot) => [slot, requireFixedId(book, slot)]),
  ) as AiTree;
}

async function placeFixedPage(
  book: Notebook,
  id: string,
  parent: string | null,
) {
  const page = book.pages.get(id);

  if (!page) return;
  if (page.archived) await book.trashBranch(id, null);
  if (page.parent !== parent && mayMove(book.pages, id, parent))
    await book.change(id, { parent });
}

async function erasedFixedIds(book: Notebook, tree: AiTree) {
  const ids = [...Object.values(tree), requireFixedId(book, "learned")];
  const erased = await command<unknown>("erased_notes", { ids });

  return new Set(
    Array.isArray(erased)
      ? erased.filter((id): id is string => typeof id === "string")
      : [],
  );
}

function forgetErased(book: Notebook, erased: Set<string>) {
  for (const id of erased) {
    if (book.pages.has(id)) book.pages.delete(id);
    book.release(id);
  }
}

async function settleRoot(
  book: Notebook,
  t: T,
  root: string,
  erased: Set<string>,
) {
  if (book.pages.has(root)) return placeFixedPage(book, root, null);
  if (erased.has(root)) return;
  book.add(t("aiTree"), "page", null, root);
  await book.change(root, { icon: ROOT_ICON });
}

async function settleFolder(
  book: Notebook,
  t: T,
  tree: AiTree,
  role: AiRole,
  erased: Set<string>,
) {
  const id = tree[role];

  if (book.pages.has(id)) return placeFixedPage(book, id, tree.root);
  if (erased.has(id)) return;
  book.add(t(ROLE_LABELS[role]), "page", tree.root, id);
}

function legacySlotPages(book: Notebook, slot: Slot, tree: AiTree) {
  const fixed = new Set<unknown>(Object.values(tree));
  const known = (id: unknown) =>
    typeof id === "string" && !fixed.has(id) ? book.pages.get(id) : undefined;

  return slotIds(book, slot).flatMap((id) => {
    const page = known(id);

    return page?.kind === "page" ? [page] : [];
  });
}

async function adoptLegacyTrees(book: Notebook, tree: AiTree) {
  for (const role of AI_ROLES)
    for (const legacy of legacySlotPages(book, role, tree))
      await mergeInto(book, legacy.id, tree[role]);
  for (const legacy of legacySlotPages(book, ROOT_SLOT, tree))
    await mergeInto(book, legacy.id, tree.root);
}

function keepOlderVersionsInStep(
  book: Notebook,
  tree: AiTree,
  erased: Set<string>,
) {
  const learned = requireFixedId(book, "learned");

  for (const slot of TREE_SLOTS)
    if (!erased.has(tree[slot])) claim(book, tree[slot], slot);
  if (book.pages.has(learned) && book.settings.get(MEMORY_PAGE_KEY) !== learned)
    book.settings.set(MEMORY_PAGE_KEY, learned);
}

export async function ensureAiTree(book: Notebook, t: T) {
  await book.pages.whole();
  const tree = fixedTree(book);
  const erased = await erasedFixedIds(book, tree);

  forgetErased(book, erased);
  await settleRoot(book, t, tree.root, erased);
  for (const role of AI_ROLES) await settleFolder(book, t, tree, role, erased);
  await adoptLegacyTrees(book, tree);
  await placeFixedPage(book, requireFixedId(book, "learned"), tree.memory);
  keepOlderVersionsInStep(book, tree, erased);

  return tree;
}

function anyAiTree(book: Notebook) {
  const root = fixedAiId(book.id, ROOT_SLOT);

  return (
    (!!root && book.pages.has(root)) ||
    TREE_SLOTS.some((slot) => slotPages(book, slot).length > 0)
  );
}

export async function settleAiTree(book: Notebook, t: T) {
  await book.pages.whole();
  if (!anyAiTree(book)) return;
  await ensureAiTree(book, t);
  await book.flush();
}

export async function ensureRoleFolder(book: Notebook, role: AiRole, t: T) {
  return (await ensureAiTree(book, t))[role];
}

export async function prepareAiHome(book: Notebook, t: T) {
  const { root } = await ensureAiTree(book, t);

  await book.flush();

  return root;
}

export async function setAiRole(
  book: Notebook,
  id: string,
  role: AiRole | null,
) {
  const page = book.pages.get(id);

  if (!page || !ROLE_KINDS.includes(page.kind)) throw Error("Invalid page");
  if (isFixedAiPage(book, id)) throw Error("Fixed AI page");
  await book.change(id, { ai: role ?? "" });
}

export async function createRolePage(
  book: Notebook,
  role: AiRole,
  t: T,
  title = "",
  text = "",
): Promise<Entry> {
  const folder = await ensureRoleFolder(book, role, t);
  const entry = book.add(title.slice(0, 200), "page", folder);

  if (text) writeMarkdown(entry, text);
  await book.change(entry.id, { ai: role });
  await book.flush();

  return entry;
}

export async function pageText(book: Notebook, id: string, limit: number) {
  const page = book.pages.get(id);

  if (!page || page.archived || !ROLE_KINDS.includes(page.kind)) return null;
  if (aiExcluded(book, id)) return null;
  const entry = await book.load(id);
  const full = markdownForAi(entry, sharingChecker(book.pages)).trim();
  const text = clippedText(full, Math.max(0, limit));

  return {
    id,
    title: page.title,
    text,
    truncated: text.length < full.length,
  };
}

export async function roleContext(book: Notebook, role: AiRole) {
  const result: ContextPage[] = [];
  let remaining = ROLE_BUDGETS[role];

  for (const page of rolePages(book, role).slice(0, ROLE_PAGE_LIMIT)) {
    if (remaining <= 0) break;
    const loaded = await pageText(book, page.id, remaining);

    if (!loaded?.text) continue;
    remaining -= loaded.text.length;
    result.push(loaded);
  }

  return result;
}

export function memoryAuto(book: Notebook) {
  return book.settings.get(MEMORY_AUTO_KEY) === true;
}

export function setMemoryAuto(book: Notebook, on: boolean) {
  book.settings.set(MEMORY_AUTO_KEY, on);
}

export async function memoryPage(book: Notebook, t: T) {
  const tree = await ensureAiTree(book, t);
  const learned = requireFixedId(book, "learned");

  if (aiExcluded(book, tree.memory))
    throw Error("The memory folder is excluded from AI");

  if (!book.pages.has(learned)) {
    const erased = await erasedFixedIds(book, tree);

    if (erased.has(learned)) throw Error("The memory page was deleted");
    book.add(t("aiMemoryLearned"), "page", tree.memory, learned);
    keepOlderVersionsInStep(book, tree, erased);
  }

  if (aiExcluded(book, learned))
    throw Error("The memory page is excluded from AI");

  return book.load(learned);
}

function legacyText(value: Record<string, unknown>) {
  return [value.instructions, value.prompt]
    .filter((part): part is string => typeof part === "string")
    .map((part) => part.trim().slice(0, ROLE_BUDGETS.template))
    .filter(Boolean)
    .join("\n\n");
}

export async function migrateTemplates(book: Notebook, t: T) {
  const stored = book.settings.get(LEGACY_TEMPLATES_KEY);

  if (stored === undefined) return;
  book.settings.delete(LEGACY_TEMPLATES_KEY);
  if (!Array.isArray(stored)) return;

  for (const value of stored.slice(0, 50)) {
    if (!value || typeof value !== "object") continue;
    const raw = value as Record<string, unknown>;
    const title = typeof raw.name === "string" ? raw.name.trim() : "";
    const text = legacyText(raw);

    if (title && text) await createRolePage(book, "template", t, title, text);
  }
}
