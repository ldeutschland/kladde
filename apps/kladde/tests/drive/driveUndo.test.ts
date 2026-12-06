import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const {
  EMPTY_STACK,
  MAX_UNDO_STEPS,
  changesBetween,
  createdStep,
  pushed,
  taken,
} = await import("../../src/drive/driveUndo");
const { recorded, recordedCreation, remember, stepDrive } =
  await import("../../src/drive/useDriveUndo");
const { createFolder, renameItem } = await import("../../src/drive/drive");

type Book = InstanceType<typeof Notebook>;

const STATE = { title: "a", parent: null, trashed: false, aiExcluded: false };

let drive: Book;

beforeEach(async () => {
  drive = await Notebook.create("Drive", "drive");
});

describe("the undo stack", () => {
  it("keep only changed items and mark created ones as trashed before", () => {
    const before = new Map([
      ["x", STATE],
      ["y", STATE],
    ]);
    const after = new Map([
      ["x", { ...STATE, title: "b" }],
      ["y", STATE],
    ]);

    expect(changesBetween(before, after)).toEqual([
      { id: "x", before: STATE, after: { ...STATE, title: "b" } },
    ]);
    expect(createdStep(new Map([["z", STATE]]))).toEqual([
      { id: "z", before: { ...STATE, trashed: true }, after: STATE },
    ]);
  });

  it("cap the history and clear redo on a new step", () => {
    let stack = EMPTY_STACK;

    for (let n = 0; n < MAX_UNDO_STEPS + 3; n++)
      stack = pushed(stack, [{ id: String(n), before: STATE, after: STATE }]);
    expect(stack.undo).toHaveLength(MAX_UNDO_STEPS);
    expect(stack.undo[0][0].id).toBe("3");

    const moved = taken(stack, "undo")!;

    expect(moved.stack.redo).toHaveLength(1);
    expect(pushed(moved.stack, moved.step).redo).toEqual([]);
    expect(pushed(stack, [])).toBe(stack);
    expect(taken(EMPTY_STACK, "redo")).toBeNull();
  });
});

describe("undoing Drive changes", () => {
  it("take back and redo a rename", async () => {
    const folder = createFolder(drive, "Alt", null);

    await recorded(drive, [folder.id], () =>
      renameItem(drive, folder.id, "Neu"),
    );
    expect(await stepDrive(drive, "undo")).toBe("done");
    expect(drive.pages.get(folder.id)?.title).toBe("Alt");
    expect(await stepDrive(drive, "redo")).toBe("done");
    expect(drive.pages.get(folder.id)?.title).toBe("Neu");
  });

  it("restore a trashed branch and trash what was created", async () => {
    const outer = createFolder(drive, "Außen", null);
    const inner = createFolder(drive, "Innen", outer.id);

    await recorded(drive, [outer.id], () =>
      drive.trashBranch(outer.id, Date.now()),
    );
    await stepDrive(drive, "undo");
    expect(drive.pages.get(inner.id)?.archived).toBeNull();

    const made = await recordedCreation(drive, async () =>
      createFolder(drive, "Neu", null),
    );

    await stepDrive(drive, "undo");
    expect(drive.pages.get(made.id)?.archived).toBeTruthy();
  });

  it("leave items alone that changed in the meantime", async () => {
    const folder = createFolder(drive, "Alt", null);

    await recorded(drive, [folder.id], () =>
      renameItem(drive, folder.id, "Neu"),
    );
    await renameItem(drive, folder.id, "Anderswo");

    expect(await stepDrive(drive, "undo")).toBe("changed");
    expect(drive.pages.get(folder.id)?.title).toBe("Anderswo");
  });

  it("never move an item into its own branch", async () => {
    const outer = createFolder(drive, "Außen", null);
    const inner = createFolder(drive, "Innen", null);

    remember(drive, [
      {
        id: outer.id,
        before: { ...STATE, title: "Außen", parent: inner.id },
        after: { ...STATE, title: "Außen", parent: null },
      },
    ]);
    await drive.change(inner.id, { parent: outer.id });

    await stepDrive(drive, "undo");
    expect(drive.pages.get(outer.id)?.parent).toBeNull();
  });
});
