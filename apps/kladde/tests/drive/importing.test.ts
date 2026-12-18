import { describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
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
