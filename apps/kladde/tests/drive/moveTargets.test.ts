import { describe, expect, it, vi } from "vitest";
import type { DriveActions, LevelUp } from "../../src/drive/driveActions";
import type { MenuEntry } from "../../src/ui/ContextMenu";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, createFolder, folderName } =
  await import("../../src/drive/drive");
const { folderIndex } = await import("../../src/drive/folderIndex");
const { fitsInto, homeOf, matchingRows, oneLevelUp, targetRows, trailOf } =
  await import("../../src/drive/moveTargets");
const { bulkMenu } = await import("../../src/drive/driveMenus");
const { translator } = await import("../../src/locale/locale");

const ROOT = "Drive";
const NOTHING = new Set<string>();

async function sampleDrive() {
  const drive = await Notebook.create("Drive", "drive");
  const archive = createFolder(drive, "Archiv", null);
  const lastYear = createFolder(drive, "2025", archive.id);
  const receipts = createFolder(drive, "Belege", lastYear.id);
  const thisYear = createFolder(drive, "2026", archive.id);
  const photos = createFolder(drive, "Fotos", null);
  const tenth = createFolder(drive, "Ordner 10", photos.id);
  const second = createFolder(drive, "Ordner 2", photos.id);
  const gone = createFolder(drive, "Alt", null);
  const letter = await addFile(drive, new File(["x"], "Brief.txt"), null);

  await drive.change(gone.id, { archived: Date.now() });

  return {
    drive,
    ids: {
      archive: archive.id,
      lastYear: lastYear.id,
      receipts: receipts.id,
      thisYear: thisYear.id,
      photos: photos.id,
      tenth: tenth.id,
      second: second.id,
      gone: gone.id,
      letter: letter.id,
    },
  };
}

function names(rows: { name: string }[]) {
  return rows.map((row) => row.name);
}

describe("the folder index behind the move sheet", () => {
  it("lists only live folders under their parent in natural order", async () => {
    const { drive, ids } = await sampleDrive();
    const index = folderIndex(drive, "de");

    expect(names(index.get(null) ?? [])).toEqual(["Archiv", "Fotos"]);
    expect(names(index.get(ids.archive) ?? [])).toEqual(["2025", "2026"]);
    expect(names(index.get(ids.photos) ?? [])).toEqual([
      "Ordner 2",
      "Ordner 10",
    ]);
    expect(index.has(ids.thisYear)).toBe(false);
  });
});

describe("the folder tree of the move sheet", () => {
  it("starts at the Drive and opens only the folders asked for", async () => {
    const { drive, ids } = await sampleDrive();
    const index = folderIndex(drive, "de");
    const closed = targetRows(index, NOTHING, NOTHING);
    const opened = targetRows(index, new Set([ids.archive]), NOTHING);

    expect(closed.map((row) => [row.id, row.depth])).toEqual([
      [null, 0],
      [ids.archive, 1],
      [ids.photos, 1],
    ]);
    expect(closed[1]).toMatchObject({ expandable: true, expanded: false });
    expect(names(opened)).toEqual(["", "Archiv", "2025", "2026", "Fotos"]);
    expect(opened.find((row) => row.id === ids.lastYear)).toMatchObject({
      depth: 2,
      expandable: true,
      expanded: false,
    });
    expect(opened.find((row) => row.id === ids.thisYear)?.expandable).toBe(
      false,
    );
  });

  it("greys out moved folders and never opens them", async () => {
    const { drive, ids } = await sampleDrive();
    const index = folderIndex(drive, "de");
    const rows = targetRows(
      index,
      new Set([ids.archive, ids.lastYear]),
      new Set([ids.archive]),
    );

    expect(names(rows)).toEqual(["", "Archiv", "Fotos"]);
    expect(rows[1]).toMatchObject({
      moving: true,
      expandable: false,
      expanded: false,
    });
  });
});

describe("searching folders in the move sheet", () => {
  it("finds folders at any depth and tells where they are", async () => {
    const { drive, ids } = await sampleDrive();
    const index = folderIndex(drive, "de");

    expect(matchingRows(index, "  BEL ", NOTHING, ROOT)).toEqual([
      {
        id: ids.receipts,
        name: "Belege",
        depth: 0,
        expandable: false,
        expanded: false,
        moving: false,
        place: "Drive / Archiv / 2025",
      },
    ]);
    expect(names(matchingRows(index, "", NOTHING, ROOT))).toEqual([
      "Archiv",
      "2025",
      "Belege",
      "2026",
      "Fotos",
      "Ordner 2",
      "Ordner 10",
    ]);
  });

  it("leaves out moved folders together with everything inside them", async () => {
    const { drive, ids } = await sampleDrive();
    const index = folderIndex(drive, "de");
    const found = matchingRows(index, "", new Set([ids.archive]), ROOT);

    expect(names(found)).toEqual(["Fotos", "Ordner 2", "Ordner 10"]);
  });

  it("stops after fifty matches", async () => {
    const drive = await Notebook.create("Drive", "drive");

    for (let count = 0; count < 60; count += 1)
      createFolder(drive, `Projekt ${count}`, null);

    const found = matchingRows(
      folderIndex(drive, "de"),
      "projekt",
      NOTHING,
      ROOT,
    );

    expect(found).toHaveLength(50);
    expect(found[0].name).toBe("Projekt 0");
  });
});

describe("where items may be moved", () => {
  it("takes a folder that is not their own place", async () => {
    const { drive, ids } = await sampleDrive();

    expect(fitsInto(drive, [ids.letter], ids.archive)).toBe(true);
    expect(fitsInto(drive, [ids.letter], null)).toBe(false);
    expect(fitsInto(drive, [ids.lastYear, ids.thisYear], ids.archive)).toBe(
      false,
    );
    expect(fitsInto(drive, [ids.letter, ids.thisYear], ids.archive)).toBe(true);
  });

  it("refuses a folder inside the moved one, a trashed folder and unknown items", async () => {
    const { drive, ids } = await sampleDrive();

    expect(fitsInto(drive, [ids.archive], ids.archive)).toBe(false);
    expect(fitsInto(drive, [ids.archive], ids.receipts)).toBe(false);
    expect(fitsInto(drive, [ids.letter], ids.gone)).toBe(false);
    expect(
      fitsInto(drive, [ids.letter, crypto.randomUUID()], ids.archive),
    ).toBe(false);
    expect(fitsInto(drive, [], ids.archive)).toBe(false);
  });
});

describe("moving one level up", () => {
  it("names the shared folder and the one above it", async () => {
    const { drive, ids } = await sampleDrive();

    expect(homeOf(drive, [ids.lastYear, ids.thisYear])).toBe(ids.archive);
    expect(oneLevelUp(drive, [ids.lastYear, ids.thisYear])).toBeNull();
    expect(oneLevelUp(drive, [ids.receipts])).toBe(ids.archive);
    expect(trailOf(drive, ids.receipts)).toEqual([
      ids.archive,
      ids.lastYear,
      ids.receipts,
    ]);
    expect(trailOf(drive, null)).toEqual([]);
  });

  it("has nowhere to go from the top or from different folders", async () => {
    const { drive, ids } = await sampleDrive();

    expect(homeOf(drive, [ids.letter])).toBeNull();
    expect(oneLevelUp(drive, [ids.letter])).toBeUndefined();
    expect(homeOf(drive, [ids.letter, ids.lastYear])).toBeUndefined();
    expect(oneLevelUp(drive, [ids.letter, ids.lastYear])).toBeUndefined();
    expect(homeOf(drive, [])).toBeUndefined();
  });

  it("calls the top of the Drive by its root name", async () => {
    const { drive, ids } = await sampleDrive();

    expect(folderName(drive, ids.archive, ROOT)).toBe("Archiv");
    expect(folderName(drive, null, ROOT)).toBe(ROOT);
    expect(folderName(drive, crypto.randomUUID(), ROOT)).toBe(ROOT);
  });
});

describe("the level up menu entry", () => {
  const t = translator("de");

  function stubActions(up: LevelUp | null) {
    const actions = {
      levelUp: vi.fn(() => up),
      move: vi.fn(),
      moveTo: vi.fn(),
      duplicate: vi.fn(),
      copy: vi.fn(),
      trash: vi.fn(),
      keepsAll: true,
    };

    return actions as typeof actions & DriveActions;
  }

  function labels(entries: MenuEntry[]) {
    return entries.flatMap((entry) =>
      typeof entry === "string" ? [] : [entry.label],
    );
  }

  function levelUpEntry(entries: MenuEntry[], name: string) {
    return entries.find(
      (entry) =>
        typeof entry !== "string" &&
        entry.label === `Nach „${name}“ verschieben`,
    );
  }

  it("moves the chosen items into the named folder", () => {
    const ids = [crypto.randomUUID(), crypto.randomUUID()];
    const actions = stubActions({ target: null, name: ROOT });
    const entry = levelUpEntry(bulkMenu(ids, actions, t), ROOT);

    if (!entry || typeof entry === "string") throw Error("No level up entry");
    entry.run();

    expect(actions.move).toHaveBeenCalledWith(ids, null);
  });

  it("keeps a folder name with replacement patterns as it is", () => {
    const actions = stubActions({ target: crypto.randomUUID(), name: "A$&B" });

    expect(levelUpEntry(bulkMenu(["x"], actions, t), "A$&B")).toBeTruthy();
  });

  it("is left out when there is no level above", () => {
    const entries = bulkMenu(["x"], stubActions(null), t);

    expect(labels(entries).some((label) => label.startsWith("Nach „"))).toBe(
      false,
    );
  });
});
