import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(() => Promise.resolve()),
}));

const { command } = await import("../../src/platform/native");
const { bytesBelow, keepTransferring, LARGE_WORK } =
  await import("../../src/drive/keepTransferring");

const TRIP = "00000002-0000-4000-8000-000000000000";
const DAY = "00000003-0000-4000-8000-000000000000";
const VIDEO = "00000004-0000-4000-8000-000000000000";
const PHOTO = "00000005-0000-4000-8000-000000000000";
const GONE = "00000006-0000-4000-8000-000000000000";
const LOOSE = "00000007-0000-4000-8000-000000000000";
const MB = 1024 * 1024;

function page(
  id: string,
  parent: string | null,
  size = 0,
  archived: number | null = null,
): Page {
  return {
    id,
    title: id,
    kind: size ? "file" : "folder",
    parent,
    order: 0,
    icon: "",
    favorite: false,
    archived,
    updated: 0,
    cover: "",
    wide: false,
    size,
  } as Page;
}

const drive = {
  pages: new Map(
    [
      page(TRIP, null),
      page(DAY, TRIP),
      page(VIDEO, DAY, 40 * MB),
      page(PHOTO, TRIP, 3 * MB),
      page(GONE, TRIP, 90 * MB, 1),
      page(LOOSE, null, 2 * MB),
    ].map((entry) => [entry.id, entry]),
  ),
} as unknown as Notebook;

describe("keeping large transfers going", () => {
  beforeEach(() => vi.mocked(command).mockClear());

  it("adds up the files below folders and skips the trash", () => {
    expect(bytesBelow(drive, [TRIP])).toBe(43 * MB);
    expect(bytesBelow(drive, [DAY, LOOSE])).toBe(42 * MB);
    expect(bytesBelow(drive, [GONE, "missing"])).toBe(0);
  });

  it("asks the app only for large work", () => {
    keepTransferring(LARGE_WORK - 1, "Dateien");
    expect(command).not.toHaveBeenCalled();

    keepTransferring(LARGE_WORK, "Dateien");
    expect(command).toHaveBeenCalledWith("drive_keep_transferring", {
      title: "Dateien",
    });
  });
});
