import { describe, expect, it, vi } from "vitest";

const answers = new Map<string, unknown>();

vi.mock("../../src/platform/native", () => ({
  fileBase64: async () => "",
  command: vi.fn(async (name: string) =>
    name === "load_state" ? new ArrayBuffer(0) : answers.get(name),
  ),
  rawCommand: vi.fn(async () => crypto.randomUUID()),
}));

const { command } = await import("../../src/platform/native");
const { Notebook } = await import("../../src/notebook/notebook");
const { addFile, createFolder } = await import("../../src/drive/drive");
const {
  NO_FILTERS,
  checkedResults,
  filterArgs,
  foundIn,
  fusedFound,
  isFiltering,
  meaningFound,
  recognitionOf,
  searchDrive,
  sinceOf,
} = await import("../../src/drive/searching");

const NOW = new Date(2026, 11, 5, 15, 30);
const DAY = 86_400_000;

function hit(doc: string, extra: Record<string, unknown> = {}) {
  return {
    doc,
    file: null,
    name: "Rechnung.pdf",
    snippet: "",
    offset: 0,
    page: 0,
    matched: "",
    label: false,
    ...extra,
  };
}

describe("drive search filters", () => {
  it("turn date ranges into a start time", () => {
    expect(sinceOf(null, NOW)).toBeNull();
    expect(sinceOf("today", NOW)).toBe(new Date(2026, 11, 5).getTime());
    expect(sinceOf("week", NOW)).toBe(NOW.getTime() - 7 * DAY);
    expect(sinceOf("month", NOW)).toBe(NOW.getTime() - 30 * DAY);
    expect(sinceOf("year", NOW)).toBe(new Date(2026, 0, 1).getTime());
  });

  it("search the shown folder unless the whole drive is chosen", () => {
    const filters = {
      ...NO_FILTERS,
      families: ["image" as const],
      size: "medium" as const,
    };

    expect(filterArgs(filters, "f", NOW)).toEqual({
      folder: "f",
      families: ["image"],
      since: null,
      min: 1_000_000,
      max: 100_000_000,
    });
    expect(filterArgs({ ...filters, everywhere: true }, "f", NOW).folder).toBe(
      null,
    );
    expect(filterArgs({ ...NO_FILTERS, size: "large" }, null, NOW)).toEqual(
      expect.objectContaining({ min: 100_000_000, max: null }),
    );
  });

  it("count as filtering only when a chip narrows the results", () => {
    expect(isFiltering(NO_FILTERS)).toBe(false);
    expect(isFiltering({ ...NO_FILTERS, everywhere: true })).toBe(false);
    expect(isFiltering({ ...NO_FILTERS, date: "today" })).toBe(true);
  });
});

describe("drive search answers", () => {
  const doc = crypto.randomUUID();

  it("keep well formed hits and drop unknown fields", () => {
    const checked = checkedResults({
      hits: [hit(doc, { extra: "x" })],
      pending: 2,
    });

    expect(checked?.pending).toBe(2);
    expect(checked?.hits).toEqual([hit(doc)]);
  });

  it("refuse the whole answer when one hit is malformed", () => {
    const broken = [
      hit("not-an-id"),
      hit(doc, { file: "x" }),
      hit(doc, { name: "x".repeat(256) }),
      hit(doc, { offset: -1 }),
      hit(doc, { page: 1.5 }),
      hit(doc, { label: "yes" }),
      hit(doc, { matched: 7 }),
    ];

    for (const wrong of broken)
      expect(
        checkedResults({ hits: [hit(doc), wrong], pending: 0 }),
      ).toBeNull();
    expect(checkedResults({ hits: [], pending: -1 })).toBeNull();
    expect(
      checkedResults({ hits: Array(201).fill(hit(doc)), pending: 0 }),
    ).toBeNull();
    expect(checkedResults(null)).toBeNull();
  });

  it("show only hits the drive still lists outside the trash", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const work = createFolder(drive, "Arbeit", null);
    const old = createFolder(drive, "Alt", null);
    const kept = await addFile(drive, new File(["a"], "Bericht.pdf"), work.id);
    const thrown = await addFile(drive, new File(["b"], "Alt.pdf"), old.id);

    await drive.trashBranch(old.id, Date.now());

    const found = foundIn(
      drive,
      [hit(kept.id), hit(thrown.id), hit(crypto.randomUUID())],
      "Drive",
    );

    expect(found.map((entry) => entry.item.id)).toEqual([kept.id]);
    expect(found[0].place).toBe("Drive / Arbeit");
  });

  it("show a file at the top when another device trashed its folder", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const old = createFolder(drive, "Alt", null);
    const left = await addFile(drive, new File(["a"], "Neu.pdf"), old.id);

    await drive.change(old.id, { archived: Date.now() });

    const found = foundIn(drive, [hit(left.id), hit(old.id)], "Drive");

    expect(found.map((entry) => entry.item.id)).toEqual([left.id]);
    expect(found[0].place).toBe("Drive");
  });

  it("fail when the native answer does not have the expected shape", async () => {
    const drive = await Notebook.create("Drive", "drive");

    answers.set("drive_search", { hits: "nope", pending: 0 });

    await expect(
      searchDrive(drive, "x", NO_FILTERS, null, 0, "Drive"),
    ).rejects.toThrow();
  });

  it("cut a long query without splitting an emoji at the limit", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const searched = vi.mocked(command);

    answers.set("drive_search", { hits: [], pending: 0 });
    searched.mockClear();
    await searchDrive(drive, `${"a".repeat(255)}😀b`, NO_FILTERS, null, 0, "");

    const [, args] = searched.mock.calls[0] as [string, { query: string }];

    expect(args.query).toBe("a".repeat(255));
    expect(args.query.isWellFormed()).toBe(true);
  });
});

describe("recognized file text", () => {
  it("maps every status to what the inspector says", () => {
    const states = {
      ready: "found",
      partial: "found",
      unsupported: "none",
      unreadable: "none",
      pending: "reading",
      remote: "waiting",
    };

    for (const [status, text] of Object.entries(states))
      expect(recognitionOf([{ status, labels: ["Strand"] }])).toEqual({
        text,
        labels: ["Strand"],
      });
  });

  it("refuses unknown states and odd labels", () => {
    expect(recognitionOf([])).toBeNull();
    expect(recognitionOf([{ status: "done" }])).toBeNull();
    expect(recognitionOf([{ status: "ready", labels: ["a‮b"] }])).toBeNull();
    expect(recognitionOf([{ status: "ready", labels: [" "] }])).toBeNull();
    expect(
      recognitionOf([{ status: "ready", labels: Array(33).fill("Strand") }]),
    ).toBeNull();
    expect(recognitionOf([{ status: "ready" }])).toEqual({
      text: "found",
      labels: [],
    });
  });
});

describe("drive hits in the search palette", () => {
  it("rank files found by words and by meaning together", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const [a, b, c] = await Promise.all(
      ["A.pdf", "B.pdf", "C.pdf"].map((name) =>
        addFile(drive, new File(["x"], name), null),
      ),
    );
    const words = foundIn(drive, [hit(a.id), hit(b.id)], "Drive");
    const meaning = foundIn(drive, [hit(b.id), hit(c.id)], "Drive");

    expect(fusedFound([words, meaning]).map((found) => found.item.id)).toEqual([
      b.id,
      a.id,
      c.id,
    ]);
  });

  it("take meaning hits only when every one is well formed", async () => {
    const drive = await Notebook.create("Drive", "drive");
    const file = await addFile(drive, new File(["x"], "Strand.jpg"), null);
    const semantic = {
      doc: file.id,
      file: crypto.randomUUID(),
      name: "Strand.jpg",
      snippet: "Sand und Meer",
      offset: 0,
      page: 0,
      matched: "Meer",
    };

    expect(meaningFound(drive, [semantic], "Drive")).toHaveLength(1);
    expect(meaningFound(drive, [semantic, { doc: "x" }], "Drive")).toEqual([]);
    expect(meaningFound(drive, "nope", "Drive")).toEqual([]);
  });
});
