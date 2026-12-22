import { describe, expect, it, vi } from "vitest";
import * as Y from "yjs";
import { BlockNoteEditor } from "@blocknote/core";
import type { Entry } from "../../src/notebook/notebook";

vi.mock("../../src/notebook/content", async (importOriginal) =>
  (await import("../support/plainContent")).plainContent(
    await importOriginal(),
  ),
);

const { blocks } = await import("../../src/notebook/content");
const { insertKeptBlocks, keepFileUrl } =
  await import("../../src/editor/keptBlocks");
const { paragraphTexts, writeParagraphs } =
  await import("../support/agentFixture");

const URL = "kladde-file:3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";

function leftPage() {
  const entry: Entry = { id: "page", kind: "page", rev: 1, doc: new Y.Doc() };

  writeParagraphs(entry, [
    ["a", "Eins"],
    ["b", "Zwei"],
  ]);
  const editor = BlockNoteEditor.create({
    initialContent: [
      { id: "a", type: "paragraph", content: "Eins" },
      { id: "b", type: "paragraph", content: "Zwei" },
    ],
  });

  return { entry, editor };
}

describe("Blocks that arrive after the page was left", () => {
  it("still land in the page at their place", () => {
    const { entry, editor } = leftPage();
    const [first] = insertKeptBlocks(
      { entry, editor },
      [{ type: "paragraph", content: "Abschrift" }],
      "a",
      "after",
    );

    insertKeptBlocks(
      { entry, editor },
      [{ type: "paragraph", content: "Danach" }],
      first.id,
      "after",
    );
    expect(paragraphTexts(entry)).toEqual([
      "Eins",
      "Abschrift",
      "Danach",
      "Zwei",
    ]);
    expect(entry.doc.getMap("meta").get("text")).toContain("Abschrift");
  });

  it("give a file block its address but never replace another one", () => {
    const { entry, editor } = leftPage();
    const [file] = insertKeptBlocks(
      { entry, editor },
      [{ type: "file", props: { name: "Plan.pdf" } }],
      "b",
      "after",
    );
    const stored = () => blocks(entry).at(-1)?.props;

    keepFileUrl(entry, file.id, URL);
    expect(stored()).toMatchObject({ name: "Plan.pdf", url: URL });
    keepFileUrl(entry, file.id, "kladde-file:later");
    keepFileUrl(entry, "missing", URL);
    expect(stored()).toMatchObject({ url: URL });
  });
});
