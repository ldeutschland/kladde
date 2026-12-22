import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";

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

    return undefined;
  }),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { AgentRun } = await import("../../src/ai/AgentRun");
const { paragraphTexts, writeParagraphs } =
  await import("../support/agentFixture");

const MODES = ["auto", "propose"];

async function notebook() {
  const book = await Notebook.create("Test");
  const database = book.add("Kunden", "database");
  const row = book.add("Zeile", "row", database.id);
  const below = book.add("Unterseite", "page", row.id);
  const other = book.add("Andere");

  await book.flush();

  const agent = (mode: string) =>
    new AgentRun(book, null, mode, async () => "yes", 60);
  const trashed = () =>
    [...book.pages.values()].filter((p) => p.archived).map((p) => p.title);

  return { book, database, row, below, other, agent, trashed };
}

describe("The AI and the trash", () => {
  it.each(MODES)("takes everything inside along in %s mode", async (mode) => {
    const { database, agent, trashed } = await notebook();
    const run = agent(mode);

    await run.call("archive_page", { id: database.id });
    await run.apply();
    expect(trashed().sort()).toEqual(["Kunden", "Unterseite", "Zeile"]);

    await run.undo();
    expect(trashed()).toEqual([]);
  });

  it("only brings back what it moved to the trash", async () => {
    const { book, database, row, agent, trashed } = await notebook();

    await book.trashBranch(row.id, 5);
    const run = agent("auto");

    await run.call("archive_page", { id: database.id });
    await run.undo();

    expect(trashed().sort()).toEqual(["Unterseite", "Zeile"]);
  });

  it.each(MODES)(
    "refuses a branch with a locked page in %s mode",
    async (mode) => {
      const { book, database, below, agent, trashed } = await notebook();

      await book.change(below.id, { aiExcluded: true });
      const run = agent(mode);
      const archive = run
        .call("archive_page", { id: database.id })
        .then(() => run.apply());

      await expect(archive).rejects.toThrow("Only the user can move this");
      expect(trashed()).toEqual([]);
    },
  );

  it("counts pages that the same proposal moves in", async () => {
    const { book, database, below, other, agent, trashed } = await notebook();
    const locked = book.add("Gesperrt", "page", other.id);

    await book.flush();
    await book.change(locked.id, { aiExcluded: true });
    const run = agent("propose");

    await run.call("move_page", { id: other.id, parent: below.id });
    await run.call("archive_page", { id: database.id });

    await expect(run.apply()).rejects.toThrow("Only the user can move this");
    expect(trashed()).toEqual([]);
  });
});

describe("AI edits and other devices", () => {
  it("keeps text typed elsewhere in the meantime", async () => {
    const { book, other, agent } = await notebook();

    writeParagraphs(other, [
      ["a", "Eins"],
      ["b", "Zwei"],
    ]);
    await book.flush();
    const phone = new Y.Doc();

    Y.applyUpdate(phone, Y.encodeStateAsUpdate(other.doc));
    const [group] = phone.getXmlFragment("blocks").toArray() as Y.XmlElement[];
    const [text] = [...group.createTreeWalker((n) => n instanceof Y.XmlText)];

    (text as Y.XmlText).insert(4, " vom Telefon");
    await agent("auto").call("append_to_page", {
      id: other.id,
      markdown: "Von der KI",
    });
    Y.applyUpdate(other.doc, Y.encodeStateAsUpdate(phone), "remote");

    expect(paragraphTexts(other)).toEqual([
      "Eins vom Telefon",
      "Zwei",
      "Von der KI",
    ]);
  });
});
