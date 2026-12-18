import { describe, expect, it, vi } from "vitest";
import type { Notebook, Page } from "../../src/notebook/notebook";
import {
  fixedDriveId,
  isFixedDriveFolder,
} from "../../src/drive/fixedDriveFolders";

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(() => Promise.resolve()),
}));

const { checkedSharedItems, ensureInbox } =
  await import("../../src/drive/sharedDrive");

const DRIVE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const ITEM = "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d";

function share(changes: Record<string, unknown> = {}) {
  return {
    id: ITEM,
    name: "Strand.mov",
    type: "video/quicktime",
    size: 1024,
    modified: 1700000000000,
    ...changes,
  };
}

function fakeDrive(pages: Page[] = []) {
  const added: [string, string, string | null, string][] = [];
  const restored: string[] = [];
  const drive = {
    id: DRIVE,
    pages: new Map(pages.map((page) => [page.id, page])),
    add: (title: string, kind: string, parent: string | null, id: string) =>
      added.push([title, kind, parent, id]),
    trashBranch: async (id: string, archived: number | null) => {
      if (archived === null) restored.push(id);
    },
    flush: async () => undefined,
  } as unknown as Notebook;

  return { drive, added, restored };
}

describe("the Drive inbox", () => {
  it("derives a fixed folder ID from the Drive", () => {
    const inbox = fixedDriveId(DRIVE, "inbox");

    expect(inbox).toBe("00000006-2b7a-4c1e-9b1a-0f6f3c2d1a00");
    expect(fixedDriveId("not-a-drive", "inbox")).toBeNull();
    expect(isFixedDriveFolder({ id: DRIVE }, inbox)).toBe(true);
    expect(isFixedDriveFolder({ id: DRIVE }, ITEM)).toBe(false);
    expect(isFixedDriveFolder({ id: DRIVE }, 7)).toBe(false);
  });

  it("keeps only well-formed shared files", () => {
    expect(
      checkedSharedItems([
        share(),
        share({ id: "../etc" }),
        share({ name: "  " }),
        share({ name: "x".repeat(300) }),
        share({ size: 0 }),
        share({ size: -1 }),
        share({ modified: 1.5 }),
        share({ type: 7 }),
        null,
      ]),
    ).toEqual([share()]);
    expect(checkedSharedItems("nonsense")).toEqual([]);
    expect(
      checkedSharedItems(Array.from({ length: 80 }, () => share())),
    ).toHaveLength(64);
  });

  it("creates the inbox once and brings it back from the trash", async () => {
    const inbox = fixedDriveId(DRIVE, "inbox")!;
    const fresh = fakeDrive();

    await expect(ensureInbox(fresh.drive, "Eingang")).resolves.toBe(inbox);
    expect(fresh.added).toEqual([["Eingang", "folder", null, inbox]]);

    const trashed = fakeDrive([
      { id: inbox, kind: "folder", archived: 5 } as unknown as Page,
    ]);

    await ensureInbox(trashed.drive, "Eingang");
    expect(trashed.added).toEqual([]);
    expect(trashed.restored).toEqual([inbox]);
  });
});
