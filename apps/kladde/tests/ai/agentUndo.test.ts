import { describe, expect, it, vi } from "vitest";

const SHARED = vi.hoisted(() => ({
  file: "0b0f6a52-6f0e-4a4b-9c11-7d2f3e4a5b6c",
  time: 100,
  label: null,
  cause: "ai",
}));

vi.mock("../../src/notebook/content", async (importOriginal) =>
  (await import("../support/plainContent")).plainContent(
    await importOriginal(),
  ),
);
vi.mock("../../src/notebook/pageMarkdown", async (importOriginal) =>
  (await import("../support/plainContent")).plainPageMarkdown(
    await importOriginal(),
  ),
);
vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) => {
    if (name === "load_state") return new ArrayBuffer(0);
    if (name === "keep_version") return 1;
    if (name === "share_versions") return { own: [SHARED], gone: [] };

    return undefined;
  }),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { AgentRun } = await import("../../src/ai/AgentRun");
const { editedSince } = await import("../../src/ai/aiUndo");
const { shareVersions } = await import("../../src/versions/versions");
const { paragraphTexts, writeParagraphs } =
  await import("../support/agentFixture");

async function notebook() {
  const book = await Notebook.create("Test");
  const page = book.add("Notiz");

  writeParagraphs(page, [["a", "Eins"]]);
  await book.flush();
  const run = new AgentRun(book, null, "auto", async () => "yes", 60);
  const make = async (title: string, parent?: string) =>
    (await run.call("create_page", {
      title,
      markdown: "Von der KI",
      ...(parent ? { parent } : {}),
    })) as { id: string };

  return { book, page, run, make };
}

describe("Undoing what the AI wrote right away", () => {
  it("removes a new page nobody touched", async () => {
    const { book, run, make } = await notebook();
    const { id } = await make("Plan");

    await run.undo();

    expect(book.pages.has(id)).toBe(false);
  });

  it("moves a new page to the trash when the user wrote in it", async () => {
    const { book, run, make } = await notebook();
    const { id } = await make("Plan");
    const entry = await book.load(id);

    writeParagraphs(entry, [["a", "Vom Nutzer"]]);
    await run.undo();

    expect(book.pages.get(id)?.archived).toBeTruthy();
    expect(paragraphTexts(entry)).toEqual(["Vom Nutzer"]);
  });

  it("keeps what is inside a new page together with it", async () => {
    const { book, run, make } = await notebook();
    const outer = await make("Außen");
    const inner = await make("Innen", outer.id);
    const own = book.add("Eigene Seite", "page", inner.id);

    await book.flush();
    await run.undo();

    const kept = [outer.id, inner.id, own.id].map((id) => book.pages.get(id));

    expect(kept.map((page) => page?.title)).toEqual([
      "Außen",
      "Innen",
      "Eigene Seite",
    ]);
    expect(kept.every((page) => page?.archived)).toBe(true);
    expect(paragraphTexts(await book.load(inner.id))).toEqual(["Von der KI"]);
  });
});

describe("Warning about later edits", () => {
  it("names pages the user changed, not ones whose version was shared", async () => {
    const { book, page, run } = await notebook();

    await run.call("append_to_page", { id: page.id, markdown: "Zwei" });
    await shareVersions(book, page);
    expect(page.doc.getMap("versions").has(SHARED.file)).toBe(true);
    expect(await editedSince(book, run.appliedChanges())).toEqual([]);
    writeParagraphs(page, [["a", "Vom Nutzer"]]);
    expect(await editedSince(book, run.appliedChanges())).toEqual(["Notiz"]);
  });
});

describe("Writing to a page the user is editing", () => {
  it("adds to the user's text and keeps working afterwards", async () => {
    const { page, run, make, book } = await notebook();
    const append = (markdown: string) =>
      run.call("append_to_page", { id: page.id, markdown });

    await append("Zwei");
    writeParagraphs(page, [
      ["a", "Eins"],
      ["b", "Vom Nutzer"],
    ]);
    await append("Drei");

    expect(paragraphTexts(page)).toEqual(["Eins", "Vom Nutzer", "Drei"]);
    expect(await run.call("read_page", { id: page.id })).toContain(
      "Vom Nutzer",
    );
    const { id } = await make("Danach");

    expect(book.pages.has(id)).toBe(true);
  });
});
