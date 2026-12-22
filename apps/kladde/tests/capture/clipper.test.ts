import { describe, expect, it } from "vitest";
import { readClip, readInbound, readableClip } from "../../src/capture/clipper";

const PNG = "iVBORw0KGgoAAAANSUhEUg==";

function clip(overrides: Record<string, unknown> = {}) {
  return {
    url: "http://wiki.intern/seite",
    title: "Seite",
    site: "wiki.intern",
    byline: "",
    published: "",
    markdown: "Text\n\n![](clip-image:0)",
    images: [""],
    ...overrides,
  };
}

function file(overrides: Record<string, unknown> = {}) {
  return {
    name: "a.png",
    mime: "image/png",
    size: 16,
    data: PNG,
    ...overrides,
  };
}

describe("browser clips", () => {
  it("accepts pages from any web address with files sent by the browser", () => {
    const inbound = readInbound({ clip: clip(), files: [file()] });

    expect(inbound.clip.url).toBe("http://wiki.intern/seite");
    expect(inbound.files[0]?.name).toBe("a.png");
  });

  it("requires a public https image when no file came along", () => {
    expect(() => readInbound({ clip: clip(), files: [null] })).toThrow();
    const fetched = readInbound({
      clip: clip({ images: ["https://cdn.example.com/a.png"] }),
      files: [null],
    });

    expect(fetched.files).toEqual([null]);
  });

  it("counts a long title in characters like the app does", () => {
    const title = "😀".repeat(200);

    expect(
      readInbound({ clip: clip({ title }), files: [file()] }).clip.title,
    ).toBe(title);
    expect(() =>
      readInbound({ clip: clip({ title: title + "a" }), files: [file()] }),
    ).toThrow();
  });

  it("refuses unsafe addresses and malformed files", () => {
    const bad = [
      { clip: clip({ url: "javascript:alert(1)" }), files: [file()] },
      { clip: clip({ url: "file:///etc/passwd" }), files: [file()] },
      { clip: clip(), files: [file({ name: "../x.png" })] },
      { clip: clip(), files: [file({ mime: "image/svg+xml" })] },
      { clip: clip(), files: [file({ data: "<script>" })] },
      { clip: clip(), files: [file({ size: "16" })] },
      { clip: clip(), files: Array.from({ length: 21 }, () => null) },
      { clip: clip({ title: 5 }), files: [file()] },
      { clip: clip(), files: "x" },
    ];

    for (const value of bad) expect(() => readInbound(value)).toThrow();
  });

  it("keeps URL clips limited to https", () => {
    expect(() =>
      readClip(clip({ images: [], url: "http://example.com/" })),
    ).toThrow();
    expect(
      readClip(clip({ images: [], url: "https://example.com/" })).url,
    ).toBe("https://example.com/");
  });
});

describe("readable clips", () => {
  const text = (value: string, styles: Record<string, boolean> = {}) => ({
    type: "text",
    text: value,
    styles,
  });

  it("removes escapes the markdown conversion left in plain text", () => {
    const [block] = readableClip([
      {
        type: "paragraph",
        props: { caption: "a\\:b", name: "x\\/y", url: "https\\://x" },
        content: [
          text('Preis\\: 5\\% \\"netto\\" \\& mehr\\?'),
          {
            type: "link",
            href: "https://example.com/a\\?b",
            content: [text("Seite\\/2")],
          },
        ],
        children: [
          { type: "paragraph", props: {}, content: [text("Kind\\@Haus")] },
        ],
      },
    ]);

    expect(block).toEqual({
      type: "paragraph",
      props: { caption: "a:b", name: "x/y", url: "https\\://x" },
      content: [
        text('Preis: 5% "netto" & mehr?'),
        {
          type: "link",
          href: "https://example.com/a\\?b",
          content: [text("Seite/2")],
        },
      ],
      children: [
        { type: "paragraph", props: {}, content: [text("Kind@Haus")] },
      ],
    });
  });

  it("keeps code and escapes that mean something as they are", () => {
    const code = { type: "codeBlock", content: [text("a\\:b")] };
    const [block, kept] = readableClip([
      {
        type: "paragraph",
        content: [text("x\\:y", { code: true }), text("\\*fett\\* \\\\ \\[")],
      },
      code,
    ]);

    expect(block).toMatchObject({
      content: [text("x\\:y", { code: true }), text("\\*fett\\* \\\\ \\[")],
    });
    expect(kept).toBe(code);
  });

  it("tidies table cells and leaves malformed blocks alone", () => {
    const [table, ...odd] = readableClip<unknown>([
      {
        type: "table",
        content: {
          type: "tableContent",
          rows: [{ cells: [[text("a\\;b")], text("c\\=d")] }, "kaputt"],
        },
      },
      null,
      "Text\\:",
      [text("x\\:")],
    ]);

    expect(table).toMatchObject({
      content: {
        rows: [{ cells: [[text("a;b")], text("c=d")] }, "kaputt"],
      },
    });
    expect(odd).toEqual([null, "Text\\:", [text("x\\:")]]);
  });
});
