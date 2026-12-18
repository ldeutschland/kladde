import { describe, expect, it } from "vitest";
import {
  BULK_PULLS,
  NO_DRIVE_SYNC,
  bulkSyncing,
  checkedDriveSync,
  pulledShare,
} from "../../src/drive/syncReport";
import { nextPhase } from "../../src/drive/useBulkSync";
import {
  NOT_INDEXING,
  checkedIndexing,
  indexingDetail,
  indexingText,
} from "../../src/drive/indexing";
import { translator } from "../../src/locale/locale";

const DRIVE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const OTHER = "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d";
const t = translator("de");

function report(changes: Record<string, unknown>) {
  return checkedDriveSync({
    space: DRIVE,
    syncing: true,
    stopped: null,
    waiting: 0,
    at: null,
    pulled: 0,
    pulling: 0,
    ...changes,
  });
}

describe("following a large Drive sync", () => {
  it("reads the progress and refuses broken counts", () => {
    expect(report({ pulled: 12, pulling: 40 })).toMatchObject({
      pulled: 12,
      pulling: 40,
    });
    expect(report({ pulled: undefined, pulling: undefined })).toMatchObject({
      pulled: 0,
      pulling: 0,
    });
    expect(report({ pulled: -1 })).toBe(NO_DRIVE_SYNC);
    expect(report({ pulling: 1.5 })).toBe(NO_DRIVE_SYNC);
  });

  it("counts as large only while many changes of this Drive come in", () => {
    expect(bulkSyncing(report({ pulling: BULK_PULLS }), DRIVE)).toBe(true);
    expect(bulkSyncing(report({ pulling: BULK_PULLS - 1 }), DRIVE)).toBe(false);
    expect(bulkSyncing(report({ pulling: 500 }), OTHER)).toBe(false);
    expect(bulkSyncing(report({ pulling: 500, syncing: false }), DRIVE)).toBe(
      false,
    );
  });

  it("shows how far the sync got and nothing once it ended", () => {
    expect(pulledShare(report({ pulled: 50, pulling: 200 }))).toBe(0.25);
    expect(pulledShare(report({ pulled: 300, pulling: 200 }))).toBe(1);
    expect(pulledShare(report({ syncing: false, pulling: 200 }))).toBeNull();
  });

  it("blocks on a large sync and opens again after a stall only once it ends", () => {
    expect(nextPhase("open", true, true)).toBe("blocked");
    expect(nextPhase("open", false, true)).toBe("open");
    expect(nextPhase("blocked", false, false)).toBe("blocked");
    expect(nextPhase("stalled", true, true)).toBe("stalled");
    expect(nextPhase("stalled", false, false)).toBe("open");
  });
});

describe("showing what is being indexed", () => {
  it("reads file and meaning progress and ignores the rest", () => {
    expect(
      checkedIndexing({ files: 340, meaning: { done: 1, total: 4 } }),
    ).toEqual({
      files: 340,
      meaning: 0.25,
    });
    expect(
      checkedIndexing({ files: -3, meaning: { done: 2, total: 0 } }),
    ).toEqual(NOT_INDEXING);
    expect(checkedIndexing("nonsense")).toEqual(NOT_INDEXING);
  });

  it("names the files first and the meaning search otherwise", () => {
    expect(indexingText({ files: 340, meaning: 0.5 }, t)).toBe(
      "Indexieren · 340 Dateien",
    );
    expect(indexingText({ files: 1, meaning: null }, t)).toBe(
      "Indexieren · 1 Datei",
    );
    expect(indexingText({ files: 0, meaning: 0.339 }, t)).toBe(
      "Indexieren · 33 %",
    );
    expect(indexingText(NOT_INDEXING, t)).toBe("");
    expect(indexingDetail({ files: 2, meaning: 0.5 }, t)).toBe(
      "2 Dateien werden für die Suche aufbereitet · Bedeutungssuche wird aufgebaut: 50 %",
    );
  });
});
