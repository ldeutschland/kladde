import { describe, expect, it, vi } from "vitest";
import type { T } from "../../src/locale/locale";

const fake = vi.hoisted(() => ({ drive: null as unknown }));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : undefined,
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

vi.mock("../../src/drive/useDrive", () => ({
  existingDrive: async () => fake.drive,
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { driveTarget, familyOf, warmDriveLinks } =
  await import("../../src/editor/driveLinks");
const { openLink } = await import("../../src/editor/openLink");
const { watchDriveRequests } = await import("../../src/drive/driveSteps");

const t = ((key: string) => key) as T;
const notebook = { pages: new Map() } as unknown as InstanceType<
  typeof Notebook
>;

async function driveWithPhoto() {
  const drive = await Notebook.create("Drive", "drive");
  const folder = drive.add("Fotos", "folder", null);
  const file = drive.add("Strand.jpg", "file", folder.id);
  const page = drive.pages.get(file.id)!;

  drive.pages.set(file.id, { ...page, size: 2048, type: "image/jpeg" });

  return { drive, folder: folder.id, file: file.id };
}

describe("Drive items behind page links", () => {
  it("stay unknown until the Drive is read", () => {
    expect(driveTarget(crypto.randomUUID())).toBeNull();
  });

  it("show files and folders with name, size and family", async () => {
    const { drive, folder, file } = await driveWithPhoto();

    fake.drive = drive;
    await warmDriveLinks();

    expect(driveTarget(file)).toEqual({
      id: file,
      kind: "file",
      name: "Strand.jpg",
      size: 2048,
      family: "image",
      trashed: false,
    });
    expect(driveTarget(folder)?.family).toBe("folder");
    expect(driveTarget(crypto.randomUUID())).toBeNull();

    await drive.change(folder, { archived: Date.now() });
    expect(driveTarget(folder)?.trashed).toBe(true);
    expect(driveTarget(file)?.trashed).toBe(false);
    await drive.change(folder, { archived: null });

    const asked: string[] = [];
    const stop = watchDriveRequests((id) => asked.push(id));
    const notify = vi.fn();
    const opener = { book: notebook, t, open: vi.fn(), notify };

    openLink(opener, "kladde:" + file);
    expect(asked).toEqual([file]);

    await drive.trashBranch(folder, Date.now());
    expect(driveTarget(file)?.trashed).toBe(true);
    openLink(opener, "kladde:" + file);
    stop();

    expect(asked).toEqual([file]);
    expect(notify).toHaveBeenCalledWith("pageTrashed");
    expect(opener.open).not.toHaveBeenCalled();
  });

  it("sort types into families", () => {
    expect(familyOf({ kind: "file", type: "video/mp4" })).toBe("video");
    expect(familyOf({ kind: "file", type: "audio/mpeg" })).toBe("audio");
    expect(familyOf({ kind: "file", type: "application/pdf" })).toBe("file");
  });
});

describe("Drive links in page text", () => {
  it("carry the file name as their label", async () => {
    const { pageLinkSpec, setPageLinkContext } =
      await import("../../src/editor/pageLinkSpec");
    const drive = fake.drive as InstanceType<typeof Notebook>;
    const photo = [...drive.pages.values()].find((p) => p.kind === "file")!;
    const anchor = { textContent: "", setAttribute: vi.fn() };
    const editor = {};
    const toExternalHTML = pageLinkSpec.implementation.toExternalHTML!;

    vi.stubGlobal("document", { createElement: () => anchor });
    setPageLinkContext(editor, { book: notebook, t });
    toExternalHTML(
      { type: "pageLink", props: { page: photo.id } } as never,
      editor as never,
    );
    vi.unstubAllGlobals();

    expect(anchor.textContent).toBe("Strand.jpg");
  });
});
