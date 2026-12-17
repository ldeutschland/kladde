import { describe, expect, it } from "vitest";
import { BlockNoteEditor, type PartialBlock } from "@blocknote/core";
import {
  CALLOUT_KINDS,
  insertCallout,
  setCalloutKind,
} from "../../src/editor/callouts";
import { LEADING_EMOJI } from "../../src/notebook/pageMarkdown";

type Kind = (typeof CALLOUT_KINDS)[number];

const BOLD = { type: "text", text: "fett", styles: { bold: true } } as const;

function kind(name: string): Kind {
  const found = CALLOUT_KINDS.find((callout) => callout.kind === name);

  if (!found) throw Error("No callout " + name);

  return found;
}

function editorWith(blocks: PartialBlock[], cursor = "a") {
  const editor = BlockNoteEditor.create({ initialContent: blocks });

  editor.setTextCursorPosition(cursor, "end");

  return editor;
}

function callout(id: string, color: string, text: string): PartialBlock {
  return {
    id,
    type: "quote",
    props: { backgroundColor: color },
    content: [{ type: "text", text, styles: {} }, BOLD],
  };
}

function look(editor: BlockNoteEditor, id: string) {
  const block = editor.getBlock(id);
  const content = (block?.content ?? []) as { text: string }[];

  return {
    type: block?.type,
    color: (block?.props as { backgroundColor?: string }).backgroundColor,
    text: content.map((part) => part.text),
  };
}

describe("callout kinds", () => {
  it("offer five kinds with their own colour, icon, name and search words", () => {
    const colors = new Set(CALLOUT_KINDS.map((callout) => callout.color));
    const icons = new Set(CALLOUT_KINDS.map((callout) => callout.icon));

    expect(CALLOUT_KINDS.map((callout) => callout.kind)).toEqual([
      "NOTE",
      "TIP",
      "IMPORTANT",
      "WARNING",
      "CAUTION",
    ]);
    expect(colors.size).toBe(CALLOUT_KINDS.length);
    expect(icons.size).toBe(CALLOUT_KINDS.length);
    expect(colors.has("default")).toBe(false);

    for (const callout of CALLOUT_KINDS) {
      expect(callout.word).toMatch(/^callout/);
      expect(callout.aliases.length).toBeGreaterThan(0);
      expect(LEADING_EMOJI.exec(callout.icon)?.[0]).toBe(callout.icon);
    }
  });
});

describe("inserting callouts", () => {
  it("turn an empty line into a callout that starts with its icon", () => {
    const editor = editorWith([{ id: "a", type: "paragraph" }]);
    const tip = kind("TIP");

    insertCallout(editor, tip);

    const [block] = editor.document;

    expect(editor.document).toHaveLength(1);
    expect(look(editor, block.id)).toEqual({
      type: "quote",
      color: tip.color,
      text: [tip.icon + " "],
    });
    expect(editor.getTextCursorPosition().block.id).toBe(block.id);
  });

  it("go below a line that has text and take the cursor along", () => {
    const editor = editorWith([
      { id: "a", type: "paragraph", content: "Text" },
    ]);

    insertCallout(editor, kind("WARNING"));

    const [text, added] = editor.document;

    expect(look(editor, text.id).text).toEqual(["Text"]);
    expect(added.type).toBe("quote");
    expect(editor.getTextCursorPosition().block.id).toBe(added.id);
  });
});

describe("switching callout kinds", () => {
  it("swaps colour and icon and keeps the text and formatting behind it", () => {
    const note = kind("NOTE");
    const caution = kind("CAUTION");
    const editor = editorWith([
      callout("a", note.color, note.icon + " Hinweis "),
      callout("b", "purple", "👩‍💻 Code "),
    ]);

    setCalloutKind(editor, "a", caution);
    setCalloutKind(editor, "b", note);

    expect(look(editor, "a")).toEqual({
      type: "quote",
      color: caution.color,
      text: [caution.icon + " Hinweis ", "fett"],
    });
    expect(look(editor, "b").text).toEqual([note.icon + " Code ", "fett"]);
    expect(editor.getBlock("b")?.content).toContainEqual(BOLD);
  });

  it("leaves plain quotes, callouts without an icon and other blocks alone", () => {
    const editor = editorWith([
      callout("a", "default", "ℹ️ Zitat "),
      callout("b", "blue", "Ohne Symbol "),
      { id: "c", type: "paragraph", content: "💡 Absatz" },
    ]);
    const before = editor.document;
    const tip = kind("TIP");

    for (const id of ["a", "b", "c", "missing"])
      setCalloutKind(editor, id, tip);

    expect(editor.document).toEqual(before);
  });
});
