import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  answers: new Map<string, unknown>(),
  calls: [] as [string, Record<string, unknown>][],
}));
const opened = vi.hoisted(() => ({ drive: null as unknown }));

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string, args: Record<string, unknown> = {}) => {
    native.calls.push([name, args]);
    if (name === "load_state") return new ArrayBuffer(0);

    return native.answers.get(name);
  }),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));
vi.mock("../../src/drive/useDrive", () => ({
  existingDrive: async () => opened.drive,
}));

const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, childPages, createFolder } =
  await import("../../src/drive/drive");
const { AgentRun } = await import("../../src/ai/AgentRun");
const { undoChanges, undoLiveRun } = await import("../../src/ai/aiUndo");
const { ensureInbox } = await import("../../src/drive/sharedDrive");

type Drive = Awaited<ReturnType<typeof Notebook.create>>;

function hit(doc: string, extra: Record<string, unknown> = {}) {
  return {
    doc,
    file: null,
    name: "",
    snippet: "",
    offset: 0,
    page: 0,
    matched: "",
    label: false,
    ...extra,
  };
}

async function setUp(mode = "auto", answer: string | null = "yes") {
  const book = await Notebook.create("Notizen", "workspace");
  const drive = (await Notebook.create("Drive", "drive")) as Drive;
  const bills = createFolder(drive, "Rechnungen", null);
  const secret = createFolder(drive, "Privat", null);
  const bill = await addFile(drive, new File(["x"], "Scan.pdf"), bills.id);
  const hidden = await addFile(
    drive,
    new File(["y"], "Tagebuch.txt"),
    secret.id,
  );
  const loose = await addFile(drive, new File(["z"], "Strand.jpg"), null);
  const asked: string[] = [];
  const run = new AgentRun(book, null, mode, async (question: string) => {
    asked.push(question);

    return answer;
  });

  drive.change(secret.id, { aiExcluded: true });
  run.drive = drive;
  opened.drive = drive;

  return { run, book, drive, bills, secret, bill, hidden, loose, asked };
}

beforeEach(() => {
  native.answers.clear();
  native.calls.length = 0;
  native.answers.set("search_content", { hits: [], pending: 0 });
  native.answers.set("semantic_search", []);
});

describe("Drive files for the AI", () => {
  it("treats folders the user excluded and everything inside them as unknown", async () => {
    const { run, drive, secret, hidden, bill } = await setUp();

    expect(run.excluded(secret.id)).toBe(true);
    expect(run.excluded(hidden.id)).toBe(true);
    expect(run.excluded(bill.id)).toBe(false);
    expect(run.excluded(drive.id)).toBe(false);
    expect(run.excluded(crypto.randomUUID())).toBe(true);
    await expect(
      run.call("read_attachment", { id: hidden.id, file: hidden.id }),
    ).rejects.toThrow("Unknown page");
  });

  it("keeps a file locked when only its excluded folder was trashed", async () => {
    const { run, drive, bills, secret, bill, hidden } = await setUp();
    const archived = Date.now();

    await drive.change(secret.id, { archived });
    await drive.change(bills.id, { archived });
    native.answers.set("drive_search", {
      hits: [hit(hidden.id), hit(bill.id)],
      pending: 0,
    });

    const found = (await run.call("search", {
      query: "scan",
      scope: "drive",
    })) as { matches: { id: string }[] };

    expect(run.excluded(hidden.id)).toBe(true);
    expect(found.matches.map((item) => item.id)).toEqual([bill.id]);
    drive.pages.delete(secret.id);
    expect(run.excluded(hidden.id)).toBe(true);
  });

  it("knows no Drive while the user has not allowed it", async () => {
    const { run, bill } = await setUp();

    run.drive = null;
    expect(run.excluded(bill.id)).toBe(true);
    await expect(
      run.call("search", { query: "scan", scope: "drive" }),
    ).rejects.toThrow("Drive unavailable");
    expect(await run.call("get_context", {})).toEqual({
      open_page: null,
      attached: [],
    });
  });

  it("names the Drive and lists a folder without the excluded one", async () => {
    const { run, drive, bills, secret, loose } = await setUp();
    const context = (await run.call("get_context", {})) as {
      drive: { id: string };
    };
    const tree = (await run.call("workspace_tree", {
      parent: drive.id,
    })) as { id: string; kind: string }[];

    expect(context.drive.id).toBe(drive.id);
    expect(tree.map((item) => item.id).sort()).toEqual(
      [bills.id, loose.id].sort(),
    );
    expect(tree.some((item) => item.id === secret.id)).toBe(false);
  });

  it("lists a file at the top once only its folder was trashed", async () => {
    const { run, drive, bills, bill } = await setUp();

    await drive.change(bills.id, { archived: Date.now() });
    const tree = (await run.call("workspace_tree", {
      parent: drive.id,
    })) as { id: string; parent: string }[];

    expect(tree.find((item) => item.id === bill.id)?.parent).toBe(drive.id);
  });

  it("finds Drive files with their folder and leaves excluded ones out", async () => {
    const { run, drive, bill, hidden } = await setUp();

    native.answers.set("drive_search", {
      hits: [hit(bill.id, { snippet: "Stadtwerke" }), hit(hidden.id)],
      pending: 0,
    });

    const found = (await run.call("search", { query: "stadtwerke" })) as {
      matches: { id: string; drive?: string; file: string | null }[];
    };

    expect(found.matches).toHaveLength(1);
    expect(found.matches[0]).toEqual(
      expect.objectContaining({
        id: bill.id,
        drive: "Drive / Rechnungen",
        file: drive.pages.get(bill.id)!.revision,
      }),
    );
    expect(
      native.calls.some(
        ([name, args]) =>
          name === "semantic_search" && args.space !== run.book.id,
      ),
    ).toBe(true);
  });

  it("searches only the notebook when asked to", async () => {
    const { run } = await setUp();

    await run.call("search", { query: "x", scope: "notebook" });
    expect(native.calls.some(([name]) => name === "drive_search")).toBe(false);
    await expect(
      run.call("search", { query: "x", scope: "web" }),
    ).rejects.toThrow("scope");
  });

  it("reads and cites a Drive file through its current revision", async () => {
    const { run, drive, bill } = await setUp();

    native.answers.set("read_attachment", {
      name: "Scan.pdf",
      status: "ready",
      text: "Rechnung\fBetrag 128,40 Euro",
      page: 0,
      next_offset: null,
    });

    await run.call("read_attachment", { id: bill.id, file: bill.id });
    const cited = await run.call("cite", {
      id: bill.id,
      quote: "Betrag 128,40 Euro",
    });
    const reads = native.calls.filter(([name]) => name === "read_attachment");

    expect(reads[0][1]).toEqual(
      expect.objectContaining({
        space: drive.id,
        doc: bill.id,
        file: drive.pages.get(bill.id)!.revision,
      }),
    );
    expect(cited).toEqual(expect.objectContaining({ link: "source:1" }));
    expect(run.citations[0]).toEqual(
      expect.objectContaining({ doc: bill.id, space: drive.id, page: 1 }),
    );
  });

  it("files a document into a new folder path and can undo it", async () => {
    const { run, drive, loose, book } = await setUp("auto");

    const moved = await run.call("move_page", {
      id: loose.id,
      folder: "Urlaub/2026",
    });
    const year = drive.pages.get(drive.pages.get(loose.id)!.parent!)!;
    const holiday = drive.pages.get(year.parent!)!;

    expect(moved).toEqual(
      expect.objectContaining({ place: "Drive / Urlaub / 2026" }),
    );
    expect([holiday.title, year.title]).toEqual(["Urlaub", "2026"]);
    expect(run.appliedChanges()).toEqual([
      expect.objectContaining({ id: loose.id, drive: true }),
    ]);
    expect(await undoChanges(book, run.appliedChanges())).toEqual([]);
    expect(drive.pages.get(loose.id)!.parent).toBeNull();
  });

  it("creates no folders for a move it refuses", async () => {
    const { run, drive, bills } = await setUp("auto");
    const before = [...drive.pages.keys()];

    await expect(
      run.call("move_page", { id: bills.id, folder: "Rechnungen/Neu/Alt" }),
    ).rejects.toThrow("Invalid parent");
    expect([...drive.pages.keys()]).toEqual(before);
    expect(run.appliedChanges()).toEqual([]);
  });

  it("undoes Drive and notebook changes of the same answer together", async () => {
    const { run, drive, bills, loose, book } = await setUp("auto");
    const page = book.add("Notiz", "database");

    await book.flush();
    await run.call("move_page", { id: loose.id, parent: bills.id });
    await run.call("move_page", { id: page.id, title: "Neu" });
    expect(drive.pages.get(loose.id)!.parent).toBe(bills.id);

    expect(await undoLiveRun(book, run, run.appliedChanges())).toEqual([]);
    expect(book.pages.get(page.id)!.title).toBe("Notiz");
    expect(drive.pages.get(loose.id)!.parent).toBeNull();
  });

  it("asks before moving a Drive file while proposing and keeps it on a no", async () => {
    const { run, drive, bills, loose, asked } = await setUp("propose", null);

    expect(
      await run.call("move_page", { id: loose.id, parent: bills.id }),
    ).toEqual({ declined: true });
    expect(asked[0]).toContain("Drive / Rechnungen");
    expect(drive.pages.get(loose.id)!.parent).toBeNull();
  });

  it("asks before moving a Drive file to the trash", async () => {
    const { run, drive, bill, asked } = await setUp("auto");

    await run.call("archive_page", { id: bill.id });

    expect(asked).toEqual([expect.stringContaining("Scan.pdf")]);
    expect(drive.pages.get(bill.id)!.archived).toBeTruthy();
    expect(childPages(drive, null).some((page) => page.id === bill.id)).toBe(
      false,
    );
  });

  it("refuses to trash a folder that holds something excluded from the AI", async () => {
    const { run, drive, bills, bill, secret } = await setUp("auto");

    await drive.change(secret.id, { parent: bills.id });
    await expect(run.call("archive_page", { id: bills.id })).rejects.toThrow(
      "Only the user can move this",
    );
    expect(drive.pages.get(bills.id)!.archived).toBeNull();
    expect(drive.pages.get(bill.id)!.archived).toBeNull();
    expect(run.appliedChanges()).toEqual([]);
  });

  it("refuses page edits on Drive files", async () => {
    const { run, bill } = await setUp("auto");

    await expect(
      run.call("append_to_page", { id: bill.id, markdown: "x" }),
    ).rejects.toThrow("Drive items");
    await expect(run.call("read_page", { id: bill.id })).rejects.toThrow(
      "read_attachment",
    );
  });

  it("never moves, renames or trashes the Drive inbox", async () => {
    const { run, drive, bills } = await setUp("auto");
    const inbox = await ensureInbox(drive, "Eingang");

    await expect(
      run.call("move_page", { id: inbox, parent: bills.id }),
    ).rejects.toThrow("fixed");
    await expect(
      run.call("move_page", { id: inbox, title: "Anders" }),
    ).rejects.toThrow("fixed");
    await expect(run.call("archive_page", { id: inbox })).rejects.toThrow(
      "fixed",
    );
    expect(drive.pages.get(inbox)).toMatchObject({
      title: "Eingang",
      parent: null,
      archived: null,
    });
  });

  it("brings a trashed folder back with its contents on undo", async () => {
    const { run, drive, bills, bill, book } = await setUp("auto");

    await run.call("archive_page", { id: bills.id });
    expect(drive.pages.get(bill.id)!.archived).toBeTruthy();

    expect(await undoChanges(book, run.appliedChanges())).toEqual([]);
    expect(drive.pages.get(bills.id)!.archived).toBeNull();
    expect(drive.pages.get(bill.id)!.archived).toBeNull();
    expect(childPages(drive, bills.id).map((page) => page.id)).toEqual([
      bill.id,
    ]);
  });
});
