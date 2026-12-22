import { describe, expect, it, vi } from "vitest";
import type { Entry } from "../../src/notebook/notebook";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) => {
    if (name === "load_state") return new ArrayBuffer(0);
    if (name === "add_file") return crypto.randomUUID();

    return undefined;
  }),
}));
vi.mock("../../src/notebook/content", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  writeMarkdown: (entry: Entry, text: string) =>
    entry.doc.getMap("meta").set("text", text),
  markdown: (entry: Entry) => entry.doc.getMap("meta").get("text"),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { importNotion } = await import("../../src/notionImport/notionImport");
const { fields } = await import("../../src/database/fields");

const OPTIONS = { root: null, remoteImages: false };

const notionId = (n: number) => n.toString(16).padStart(32, "a");

function exported(path: string, text: string) {
  const file = new File([text], path.slice(path.lastIndexOf("/") + 1));

  Object.defineProperty(file, "webkitRelativePath", { value: path });

  return file;
}

function textOf(entry: Entry) {
  return String(entry.doc.getMap("meta").get("text"));
}

async function importedPage(body: string, files: string[] = []) {
  const book = await Notebook.create("Import");
  const result = await importNotion(
    book,
    [
      exported(`X/Seite ${notionId(1)}.md`, "# Seite\n\n" + body),
      ...files.map((name) => exported("X/Seite/" + name, "Inhalt")),
    ],
    OPTIONS,
  );

  return { result, text: textOf(await book.load(result.first)) };
}

describe("importing Notion pages", () => {
  it("keeps code that looks like a link", async () => {
    const body = "```js\nhandlers[type](event);\n```\n\nNutze `map[key](x)`.";

    expect((await importedPage(body)).text).toBe(body);
  });

  it.each([
    ["on its own line", "[Plan.pdf](Seite/Plan.pdf)"],
    ["within a line", "Siehe [Plan.pdf](Seite/Plan.pdf) dazu"],
    ["in a list", "- [Plan.pdf](Seite/Plan.pdf)"],
    ["in a callout", "<aside>\n💡\n\n[Plan.pdf](Seite/Plan.pdf)\n</aside>"],
  ])("imports a file %s", async (_, body) => {
    const { result, text } = await importedPage(body, ["Plan.pdf"]);

    expect(result).toMatchObject({ files: 1, skipped: [] });
    expect(text).toMatch(/!\[Plan\.pdf\]\(kladde-file:[0-9a-f-]{36}\)/);
  });

  it("imports a file once when a page links it twice", async () => {
    const body = "[a](Seite/Plan.pdf)\n\n[b](Seite/Plan.pdf)";
    const { result } = await importedPage(body, ["Plan.pdf"]);

    expect(result.files).toBe(1);
  });
});

describe("importing Notion databases", () => {
  it("gives rows with the same title their own text", async () => {
    const table = "Name,Wer,Tag\nTreffen,Anna,Mo\nTreffen,Ben,Di\nTreffen,,\n";
    const page = (values: string, text: string) =>
      `# Treffen\n\n${values}${text}\n`;
    const book = await Notebook.create("Import");
    const result = await importNotion(
      book,
      [
        exported(`X/Log ${notionId(9)}.csv`, table),
        exported(`X/Log/Treffen ${notionId(2)}.md`, page("", "ohne Werte")),
        exported(
          `X/Log/Treffen ${notionId(3)}.md`,
          page("Wer: Ben\nTag: Di\n\n", "mit Ben"),
        ),
        exported(
          `X/Log/Treffen ${notionId(4)}.md`,
          page("Wer: Anna\nTag: Mo\n\n", "mit Anna"),
        ),
      ],
      OPTIONS,
    );
    const database = await book.load(result.first);
    const who = [...fields(database).values()].find((f) => f.name === "Wer")!;
    const order = database.doc.getArray<string>("row_order").toArray();
    const rows = await Promise.all(order.map((id) => book.load(id)));

    expect(
      rows.map((row) => [
        row.doc.getMap("properties").get(who.id),
        textOf(row).trim(),
      ]),
    ).toEqual([
      ["Anna", "mit Anna"],
      ["Ben", "mit Ben"],
      [undefined, "ohne Werte"],
    ]);
  });
});
