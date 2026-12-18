import { describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import { MAX_TEXT_BYTES, previewKind } from "../../src/drive/previewKinds";

function file(name: string, type: string, size = 10): DriveItem {
  return {
    id: crypto.randomUUID(),
    kind: "file",
    name,
    parent: null,
    size,
    type,
    modified: 0,
    archived: null,
  };
}

describe("drive previews", () => {
  it("show images, pdfs, media and plain text", () => {
    expect(previewKind(file("Strand.JPG", "image/jpeg"))).toBe("image");
    expect(previewKind(file("Scan.pdf", "application/pdf"))).toBe("pdf");
    expect(previewKind(file("Interview.m4a", "audio/x-m4a"))).toBe("media");
    expect(previewKind(file("Urlaub.mp4", "video/mp4"))).toBe("media");
    expect(previewKind(file("notes.md", "text/markdown"))).toBe("text");
    expect(previewKind(file("log.txt", ""))).toBe("text");
  });

  it("never render markup that could run in the app", () => {
    expect(previewKind(file("logo.svg", "image/svg+xml"))).toBeNull();
    expect(previewKind(file("seite.html", "text/html"))).toBeNull();
    expect(previewKind(file("seite.txt", "text/html"))).toBeNull();
  });

  it("need the name and the type to agree", () => {
    expect(previewKind(file("bild.html", "image/png"))).toBeNull();
    expect(previewKind(file("bild.png", "application/pdf"))).toBeNull();
    expect(previewKind(file("film.mov", "video/mp4"))).toBeNull();
  });

  it("leave large text and folders to the download", () => {
    expect(
      previewKind(file("groß.txt", "text/plain", MAX_TEXT_BYTES + 1)),
    ).toBeNull();
    expect(previewKind({ ...file("Ordner", ""), kind: "folder" })).toBeNull();
  });
});
