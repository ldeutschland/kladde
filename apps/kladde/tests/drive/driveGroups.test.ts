import { describe, expect, it } from "vitest";
import type { DriveItem } from "../../src/drive/drive";
import { kindOf } from "../../src/drive/driveKinds";
import {
  dateBucket,
  groupItems,
  matchesFilters,
} from "../../src/drive/driveGroups";
import { sortChoice } from "../../src/drive/driveListing";
import { NO_FILTERS } from "../../src/drive/searching";
import { translator } from "../../src/locale/locale";

const t = translator("de");
const DAY = 86_400_000;
const NOW = new Date(2026, 11, 17, 15, 0).getTime();

function item(name: string, changes: Partial<DriveItem> = {}): DriveItem {
  return {
    id: crypto.randomUUID(),
    kind: "file",
    name,
    parent: null,
    size: 10,
    type: "",
    modified: NOW,
    archived: null,
    ...changes,
  };
}

function names(items: DriveItem[]) {
  return items.map((entry) => entry.name);
}

describe("telling what kind a Drive item is", () => {
  it("looks at the extension first and the media type second", () => {
    expect(kindOf(item("Foto.HEIC"))).toBe("image");
    expect(kindOf(item("Plan.numbers"))).toBe("spreadsheet");
    expect(kindOf(item("scan", { type: "application/pdf" }))).toBe("pdf");
    expect(kindOf(item("Ton", { type: "audio/mpeg" }))).toBe("audio");
    expect(kindOf(item("seltsam.xyz"))).toBe("other");
    expect(kindOf(item("constructor"))).toBe("other");
    expect(kindOf(item("Belege", { kind: "folder" }))).toBe("folder");
  });
});

describe("grouping a folder", () => {
  it("puts days into buckets from today back to earlier years", () => {
    const bucket = (daysAgo: number) =>
      dateBucket(NOW - daysAgo * DAY, NOW, t).label;

    expect(bucket(0)).toBe("Heute");
    expect(bucket(-3)).toBe("Heute");
    expect(bucket(1)).toBe("Gestern");
    expect(bucket(6)).toBe("Letzte 7 Tage");
    expect(bucket(29)).toBe("Letzte 30 Tage");
    expect(bucket(200)).toBe("Früher in diesem Jahr");
    expect(bucket(400)).toBe("2025");
    expect(bucket(800)).toBe("2024");
  });

  it("counts whole days across the change to summer time", () => {
    const afterChange = new Date(2026, 2, 30, 12).getTime();
    const dayBefore = new Date(2026, 2, 28, 12).getTime();

    expect(dateBucket(dayBefore, afterChange, t).key).toBe("week");
    expect(
      dateBucket(new Date(2026, 2, 29, 12).getTime(), afterChange, t).key,
    ).toBe("yesterday");
  });

  it("keeps the sorted order inside each group and orders the groups", () => {
    const items = [
      item("b.pdf", { modified: NOW - 400 * DAY }),
      item("Ordner", { kind: "folder" }),
      item("a.jpg", { modified: NOW - DAY }),
      item("c.pdf"),
    ];
    const byKind = groupItems(items, "kind", NOW, t);
    const byDate = groupItems(items, "date", NOW, t);

    expect(names(byKind.items)).toEqual(["Ordner", "a.jpg", "b.pdf", "c.pdf"]);
    expect(byKind.sections.map((section) => section.head?.label)).toEqual([
      "Ordner",
      "Bilder",
      "PDFs",
    ]);
    expect(byKind.sections.map((section) => section.count)).toEqual([1, 1, 2]);
    expect(names(byDate.items)).toEqual(["Ordner", "c.pdf", "a.jpg", "b.pdf"]);
    expect(byDate.sections.map((section) => section.head?.label)).toEqual([
      "Heute",
      "Gestern",
      "2025",
    ]);
  });

  it("keeps everything in one section without grouping", () => {
    const items = [item("a"), item("b")];

    expect(groupItems(items, "none", NOW, t)).toEqual({
      items,
      sections: [{ head: null, count: 2 }],
    });
  });
});

describe("filtering a folder", () => {
  const now = new Date(NOW);

  it("matches kinds, dates and sizes and leaves folders out of size filters", () => {
    const pdf = item("Rechnung.pdf", { size: 5_000_000 });
    const old = item("alt.jpg", { modified: NOW - 90 * DAY });
    const folder = item("Belege", { kind: "folder", size: 0 });

    expect(matchesFilters(pdf, { ...NO_FILTERS, families: ["pdf"] }, now)).toBe(
      true,
    );
    expect(matchesFilters(old, { ...NO_FILTERS, families: ["pdf"] }, now)).toBe(
      false,
    );
    expect(
      matchesFilters(folder, { ...NO_FILTERS, families: ["folder"] }, now),
    ).toBe(true);
    expect(matchesFilters(old, { ...NO_FILTERS, date: "month" }, now)).toBe(
      false,
    );
    expect(matchesFilters(pdf, { ...NO_FILTERS, size: "medium" }, now)).toBe(
      true,
    );
    expect(matchesFilters(pdf, { ...NO_FILTERS, size: "small" }, now)).toBe(
      false,
    );
    expect(matchesFilters(folder, { ...NO_FILTERS, size: "small" }, now)).toBe(
      false,
    );
  });
});

describe("choosing how to sort", () => {
  it("turns the order around on the same key and keeps it on a new one", () => {
    expect(sortChoice({ sort: "name", descending: false }, "name")).toEqual({
      descending: true,
    });
    expect(sortChoice({ sort: "name", descending: true }, "size")).toEqual({
      sort: "size",
    });
  });
});
