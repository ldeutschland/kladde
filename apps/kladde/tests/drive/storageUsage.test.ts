import { describe, expect, it } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";
import { checkedStorage, trashedBytes } from "../../src/drive/storageUsage";

const SERVER = { used: 900, quota: 5000, drive: 600 };

function drive(pages: Partial<Page>[]) {
  return {
    pages: new Map(pages.map((page, index) => [String(index), page])),
  } as unknown as Notebook;
}

describe("drive storage", () => {
  it("reads the native answer only when every number makes sense", () => {
    expect(
      checkedStorage({
        stored: 10,
        waiting: 4,
        signed_in: true,
        server: SERVER,
      }),
    ).toEqual({
      stored: 10,
      waiting: 4,
      signedIn: true,
      icloud: false,
      server: SERVER,
    });
    expect(
      checkedStorage({
        stored: 10,
        waiting: 0,
        signed_in: false,
        server: SERVER,
      }),
    ).toEqual({
      stored: 10,
      waiting: 0,
      signedIn: false,
      icloud: false,
      server: null,
    });
    expect(
      checkedStorage({
        stored: 10,
        waiting: 0,
        signed_in: true,
        icloud: true,
        server: { used: 600, quota: null, drive: 600 },
      }),
    ).toEqual({
      stored: 10,
      waiting: 0,
      signedIn: true,
      icloud: true,
      server: { used: 600, quota: null, drive: 600 },
    });
    expect(
      checkedStorage({
        stored: 1,
        waiting: 0,
        signed_in: true,
        server: { ...SERVER, quota: null },
      })?.server,
    ).toEqual({ ...SERVER, quota: null });
    expect(
      checkedStorage({
        stored: 1,
        waiting: 0,
        signed_in: true,
        server: { ...SERVER, quota: 0 },
      })?.server,
    ).toBeNull();
    expect(
      checkedStorage({ stored: 1, waiting: 2, signed_in: false }),
    ).toBeNull();
    expect(checkedStorage({ stored: -1, waiting: 0 })).toBeNull();
    expect(checkedStorage(null)).toBeNull();
  });

  it("counts only trashed files in the trash", () => {
    expect(
      trashedBytes(
        drive([
          { kind: "file", archived: 5, size: 300 },
          { kind: "file", archived: null, size: 700 },
          { kind: "folder", archived: 5, size: 999 },
          { kind: "file", archived: 5, size: -20 },
          { kind: "file", archived: 5, size: 40 },
        ]),
      ),
    ).toBe(340);
  });
});
