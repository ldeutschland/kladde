import { describe, expect, it, vi } from "vitest";
import type { T } from "../../src/locale/locale";
import {
  FIXED_SLOTS,
  fixedAiId,
  isFixedAiPage,
} from "../../src/ai/fixedAiPages";

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
}));
vi.mock("../../src/notebook/content", async (importOriginal) =>
  (await import("../support/plainContent")).plainContent(
    await importOriginal(),
  ),
);

const { Notebook } = await import("../../src/notebook/notebook");
const { markdown, writeMarkdown } = await import("../../src/notebook/content");
const {
  AI_ROLES,
  ROLE_LABELS,
  aiExcluded,
  aiRootId,
  ensureAiTree,
  memoryPage,
  pageRole,
  settleAiTree,
} = await import("../../src/ai/aiPages");

const NOTEBOOK = "1234abcd-5678-4abc-9def-0123456789ab";
const OTHER_NOTEBOOK = "1234abcd-5678-4abc-9def-0123456789ac";
const t = ((key: string) => key) as T;

async function notebook() {
  return Notebook.create("Notizbuch");
}

describe("fixed AI page IDs", () => {
  it("derives one ID per slot from the notebook that sorts before random IDs", () => {
    expect(FIXED_SLOTS.map((slot) => fixedAiId(NOTEBOOK, slot))).toEqual([
      "00000001-5678-4abc-9def-0123456789ab",
      "00000002-5678-4abc-9def-0123456789ab",
      "00000003-5678-4abc-9def-0123456789ab",
      "00000004-5678-4abc-9def-0123456789ab",
      "00000005-5678-4abc-9def-0123456789ab",
    ]);
  });

  it("gives no ID for a notebook ID that is not a random UUID", () => {
    for (const id of [
      "",
      "book",
      NOTEBOOK.toUpperCase(),
      "1234abcd-5678-1abc-9def-0123456789ab",
      NOTEBOOK + "0",
      " " + NOTEBOOK,
    ])
      expect(fixedAiId(id, "root")).toBeNull();
  });

  it("recognises only the fixed IDs of the same notebook", () => {
    const book = { id: NOTEBOOK };
    const memory = fixedAiId(NOTEBOOK, "memory");

    expect(isFixedAiPage(book, memory)).toBe(true);
    expect(isFixedAiPage({ id: OTHER_NOTEBOOK }, memory)).toBe(false);
    expect(isFixedAiPage({ id: "book" }, memory)).toBe(false);
    for (const id of [
      "00000006-5678-4abc-9def-0123456789ab",
      NOTEBOOK,
      "",
      null,
      undefined,
      4,
    ])
      expect(isFixedAiPage(book, id)).toBe(false);
  });
});

describe("setting up the AI tree", () => {
  it("creates the tree under the fixed IDs and points older versions at it", async () => {
    const book = await notebook();
    const tree = await ensureAiTree(book, t);

    expect(tree).toEqual({
      root: fixedAiId(book.id, "root"),
      instructions: fixedAiId(book.id, "instructions"),
      template: fixedAiId(book.id, "template"),
      memory: fixedAiId(book.id, "memory"),
    });
    expect(book.pages.get(tree.root)).toMatchObject({
      parent: null,
      title: "aiTree",
      icon: "✨",
    });

    for (const role of AI_ROLES) {
      expect(book.pages.get(tree[role])).toMatchObject({
        parent: tree.root,
        title: ROLE_LABELS[role],
      });
      expect(book.settings.get("aiFolder:" + role)).toBe(tree[role]);
      expect(book.settings.get("aiTree:" + tree[role])).toBe(role);
    }

    expect(book.settings.get("aiRoot")).toBe(tree.root);
    expect(aiRootId(book)).toBe(tree.root);
  });

  it("adds nothing when run again", async () => {
    const book = await notebook();

    await ensureAiTree(book, t);
    const before = [...book.pages.keys()].sort();

    await ensureAiTree(book, t);
    expect([...book.pages.keys()].sort()).toEqual(before);
  });

  it("puts a moved or trashed fixed page back in place", async () => {
    const book = await notebook();
    const tree = await ensureAiTree(book, t);
    const elsewhere = book.add("Woanders");

    await book.change(tree.root, { parent: elsewhere.id });
    await book.trashBranch(tree.memory, 5);
    await ensureAiTree(book, t);
    expect(book.pages.get(tree.root)?.parent).toBeNull();
    expect(book.pages.get(tree.memory)).toMatchObject({
      parent: tree.root,
      archived: null,
    });
  });
});

describe("taking over a legacy AI tree", () => {
  it("moves the legacy pages into the fixed folders and trashes the emptied legacy folders", async () => {
    const book = await notebook();
    const legacyRoot = book.add("KI alt");
    const legacyRules = book.add("Anweisungen alt", "page", legacyRoot.id);
    const rule = book.add("Tonfall", "page", legacyRules.id);
    const loose = book.add("Notiz", "page", legacyRoot.id);

    book.settings.set("aiRoot", legacyRoot.id);
    book.settings.set("aiTree:" + legacyRoot.id, "root");
    book.settings.set("aiFolder:instructions", legacyRules.id);
    book.settings.set("aiTree:" + legacyRules.id, "instructions");
    await book.flush();
    const tree = await ensureAiTree(book, t);

    expect(book.pages.get(rule.id)?.parent).toBe(tree.instructions);
    expect(pageRole(book, book.pages.get(rule.id))).toBe("instructions");
    expect(book.pages.get(loose.id)?.parent).toBe(tree.root);
    expect(book.pages.get(legacyRules.id)?.archived).toBeTruthy();
    expect(book.pages.get(legacyRoot.id)?.archived).toBeTruthy();
    expect(book.settings.get("aiRoot")).toBe(tree.root);
    expect(book.settings.get("aiTree:" + legacyRules.id)).toBe("instructions");
  });

  it("keeps pages excluded from AI when they leave an excluded legacy folder", async () => {
    const book = await notebook();
    const legacyMemory = book.add("Erinnerungen alt");
    const secret = book.add("Privat", "page", legacyMemory.id);

    book.settings.set("aiFolder:memory", legacyMemory.id);
    await book.change(legacyMemory.id, { aiExcluded: true });
    await book.flush();
    const tree = await ensureAiTree(book, t);

    expect(book.pages.get(secret.id)?.parent).toBe(tree.memory);
    expect(book.pages.get(secret.id)?.aiExcluded).toBe(true);
    expect(aiExcluded(book, tree.memory)).toBe(false);
  });

  it("keeps the legacy learned page and starts the fixed one empty", async () => {
    const book = await notebook();
    const legacy = book.add("Gelernt");
    const child = book.add("Projekte", "page", legacy.id);

    writeMarkdown(legacy, "Mag grünen Tee");
    book.settings.set("aiMemoryPage", legacy.id);
    await book.flush();
    await ensureAiTree(book, t);
    const learned = fixedAiId(book.id, "learned")!;

    expect(book.pages.has(learned)).toBe(false);
    expect(book.pages.get(legacy.id)?.archived).toBeNull();
    expect(book.pages.get(child.id)?.archived).toBeNull();
    expect(markdown(await book.load(legacy.id))).toContain("Mag grünen Tee");

    const entry = await memoryPage(book, t);

    expect(entry.id).toBe(learned);
    expect(markdown(entry)).not.toContain("Mag grünen Tee");
    expect(book.settings.get("aiMemoryPage")).toBe(learned);
  });

  it("leaves a legacy learned page alone while it is excluded from AI", async () => {
    const book = await notebook();
    const legacy = book.add("Gelernt");

    book.settings.set("aiMemoryPage", legacy.id);
    await book.change(legacy.id, { aiExcluded: true });
    await book.flush();
    await ensureAiTree(book, t);
    expect(book.pages.has(fixedAiId(book.id, "learned")!)).toBe(false);
    expect(book.pages.get(legacy.id)?.archived).toBeNull();
  });
});

describe("settling the AI tree after sync", () => {
  it("leaves a notebook without an AI tree alone", async () => {
    const book = await notebook();
    const page = book.add("Seite");

    await book.flush();
    await settleAiTree(book, t);
    expect([...book.pages.keys()]).toEqual([page.id]);
  });

  it("replaces a synced legacy tree with the fixed one", async () => {
    const book = await notebook();
    const legacyRoot = book.add("KI alt");

    book.settings.set("aiRoot", legacyRoot.id);
    await book.flush();
    await settleAiTree(book, t);
    expect(aiRootId(book)).toBe(fixedAiId(book.id, "root"));
    expect(book.pages.get(legacyRoot.id)?.archived).toBeTruthy();
    expect(book.dirty.size).toBe(0);
  });
});

describe("the learned memory page", () => {
  it("lives under a fixed ID in the memory folder", async () => {
    const book = await notebook();
    const entry = await memoryPage(book, t);

    expect(entry.id).toBe(fixedAiId(book.id, "learned"));
    expect(book.pages.get(entry.id)?.parent).toBe(fixedAiId(book.id, "memory"));
    expect(book.settings.get("aiMemoryPage")).toBe(entry.id);
    expect((await memoryPage(book, t)).id).toBe(entry.id);
  });

  it("is refused while the memory folder is excluded from AI", async () => {
    const book = await notebook();
    const tree = await ensureAiTree(book, t);

    await book.change(tree.memory, { aiExcluded: true });
    await expect(memoryPage(book, t)).rejects.toThrow(
      "The memory folder is excluded from AI",
    );
  });
});
