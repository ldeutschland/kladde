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
  withdrawn,
} = await import("../../src/drive/driveUndo");
const {
  recorded,
  recordedCreation,
  recordedStep,
  remember,
  stepDrive,
  undoStep,
} = await import("../../src/drive/useDriveUndo");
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

  it("withdraw exactly the given step and move it to redo", () => {
    const first = [{ id: "a", before: STATE, after: STATE }];
    const second = [{ id: "b", before: STATE, after: STATE }];
    const stack = pushed(pushed(EMPTY_STACK, first), second);

    expect(withdrawn(stack, first)).toEqual({ undo: [second], redo: [first] });
    expect(withdrawn(stack, [...first])).toBeNull();
    expect(withdrawn(EMPTY_STACK, first)).toBeNull();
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

  it("say so when the old folder is gone and the move cannot be undone", async () => {
    const old = createFolder(drive, "Alt", null);
    const target = createFolder(drive, "Neu", null);
    const moved = createFolder(drive, "Innen", old.id);
    const step = await recordedStep(drive, [moved.id], () =>
      drive.change(moved.id, { parent: target.id }),
    );

    await drive.trashBranch(old.id, Date.now());

    expect(await undoStep(drive, step)).toBe("changed");
    expect(drive.pages.get(moved.id)?.parent).toBe(target.id);
  });

  it("take back only the toast's own step even after a later one", async () => {
    const first = createFolder(drive, "Eins", null);
    const second = createFolder(drive, "Zwei", null);
    const firstStep = await recordedStep(drive, [first.id], () =>
      renameItem(drive, first.id, "Eins neu"),
    );

    await recordedStep(drive, [second.id], () =>
      renameItem(drive, second.id, "Zwei neu"),
    );

    expect(await undoStep(drive, firstStep)).toBe("done");
    expect(drive.pages.get(first.id)?.title).toBe("Eins");
    expect(drive.pages.get(second.id)?.title).toBe("Zwei neu");
    expect(await undoStep(drive, firstStep)).toBe("none");
    expect(await stepDrive(drive, "undo")).toBe("done");
    expect(drive.pages.get(second.id)?.title).toBe("Zwei");
  });

  it("redo a step the toast took back", async () => {
    const folder = createFolder(drive, "Alt", null);
    const step = await recordedStep(drive, [folder.id], () =>
      renameItem(drive, folder.id, "Neu"),
    );

    await undoStep(drive, step);
    expect(await stepDrive(drive, "redo")).toBe("done");
    expect(drive.pages.get(folder.id)?.title).toBe("Neu");
  });

  it("record no step when nothing changed", async () => {
    const folder = createFolder(drive, "Gleich", null);
    const step = await recordedStep(drive, [folder.id], () =>
      renameItem(drive, folder.id, "Gleich"),
    );

    expect(step).toEqual([]);
    expect(await stepDrive(drive, "undo")).toBe("none");
  });
});
