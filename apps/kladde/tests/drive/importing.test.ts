import { describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({ storing: async () => {} }));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    if (name === "load_state") return new ArrayBuffer(0);

    return name === "forget_notes" ? args.ids : undefined;
  }),
  rawCommand: vi.fn(async () => {
    await native.storing();

    return crypto.randomUUID();
  }),
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { MAX_IMPORT_FILES, gathered, importInto, isJunk, pickedFiles } =
  await import("../../src/drive/importing");

function picked(path: string) {
  const file = new File(["x"], path.split("/").at(-1)!);

  Object.defineProperty(file, "webkitRelativePath", { value: path });

  return file;
}

describe("drive folder import", () => {
  it("keeps the folder path of picked files and drops system clutter", () => {
    const incoming = pickedFiles([
      picked("Urlaub/Strand/a.jpg"),
      picked("Urlaub/.DS_Store"),
      picked("Urlaub/._a.jpg"),
      picked("Urlaub/b.txt"),
      new File(["y"], "lose.txt"),
    ]);

    expect(
      incoming.map(({ folders, file }) => [...folders, file.name].join("/")),
    ).toEqual(["Urlaub/Strand/a.jpg", "Urlaub/b.txt", "lose.txt"]);
    expect(isJunk("Thumbs.db")).toBe(true);
    expect(isJunk("Notiz.txt")).toBe(false);
  });

  it("refuses more files or deeper folders than allowed", () => {
    const deep =
      Array.from({ length: 40 }, (_, n) => "d" + n).join("/") + "/x.txt";

    expect(() => pickedFiles([picked(deep)])).toThrow();
    expect(() =>
      pickedFiles(
        Array.from({ length: MAX_IMPORT_FILES + 1 }, () => new File([], "a")),
      ),
    ).toThrow();
  });

  it("stops reading a dropped folder that never runs out of entries", async () => {
    const endless = {
      name: "Endlos",
      isFile: false,
      isDirectory: true,
      createReader: () => ({
        readEntries: (done: (batch: FileSystemEntry[]) => void) =>
          done(
            Array.from({ length: 100 }, (_, n) => ({
              name: n + ".txt",
              isFile: true,
              isDirectory: false,
            })) as unknown as FileSystemEntry[],
          ),
      }),
    } as unknown as FileSystemEntry;

    await expect(gathered([endless])).rejects.toThrow();
  });

  it("goes on when one of the files is deleted while it is imported", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const titles = () => [...drive.pages.values()].map((page) => page.title);

    native.storing = async () => {
      const [gone] = [...drive.pages.values()].filter(
        (page) => page.title === "b.txt",
      );

      if (gone) await drive.eraseMany([gone.id]);
    };

    const files = ["a.txt", "b.txt", "c.txt"].map(picked);

    await importInto(drive, pickedFiles(files), null, () => {});

    native.storing = async () => {};

    expect(titles().sort()).toEqual(["a.txt", "c.txt"]);
  });

  it("still stops when a file cannot be stored", async () => {
    const drive = await Notebook.create("Drive", "drive");

    native.storing = async () => {
      throw Error("disk full");
    };

    const adding = importInto(
      drive,
      pickedFiles([picked("a")]),
      null,
      () => {},
    );

    await expect(adding).rejects.toThrow("disk full");

    native.storing = async () => {};

    expect(drive.pages.size).toBe(0);
  });

  it("builds each folder once and files land in the right one", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const left: number[] = [];

    await importInto(
      drive,
      pickedFiles([
        picked("Urlaub/Strand/a.jpg"),
        picked("Urlaub/Strand/b.jpg"),
        picked("Urlaub/c.txt"),
      ]),
      null,
      (count) => left.push(count),
    );

    const pages = [...drive.pages.values()];
    const named = (title: string) =>
      pages.find((page) => page.title === title)!;

    expect(pages.filter((page) => page.kind === "folder")).toHaveLength(2);
    expect(named("Strand").parent).toBe(named("Urlaub").id);
    expect(named("a.jpg").parent).toBe(named("Strand").id);
    expect(named("c.txt").parent).toBe(named("Urlaub").id);
    expect(left).toEqual([3, 2, 1]);
  });
});
