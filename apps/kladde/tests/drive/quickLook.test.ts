import { afterEach, describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import { quickLookable } from "../../src/drive/previewKinds";

function file(name: string, type = ""): DriveItem {
  return {
    id: crypto.randomUUID(),
    kind: "file",
    name,
    parent: null,
    size: 10,
    type,
    modified: 0,
    archived: null,
  };
}

const app = globalThis as { isTauri?: boolean };

afterEach(() => {
  delete app.isTauri;
});

describe("quick look", () => {
  it("opens office files, photos and archives in the app only", () => {
    app.isTauri = true;

    for (const name of ["Bericht.docx", "Zahlen.XLSX", "IMG_1.heic", "a.zip"])
      expect(quickLookable(file(name)), name).toBe(true);
    for (const name of ["seite.html", "logo.svg", "run.sh", "Bild.png"])
      expect(quickLookable(file(name, "image/png")), name).toBe(false);
    expect(quickLookable({ ...file("Ordner.docx"), kind: "folder" })).toBe(
      false,
    );
    delete app.isTauri;
    expect(quickLookable(file("Bericht.docx"))).toBe(false);
  });
});
