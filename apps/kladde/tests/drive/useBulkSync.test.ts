import { afterEach, describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { BULK_PULLS, NO_DRIVE_SYNC } from "../../src/drive/syncReport";

vi.mock("../../src/drive/useDrive", () => ({
  useApplyingRemote: () => false,
}));
vi.mock("../../src/drive/useDriveSync", () => ({
  useDriveSyncReport: () => ({
    ...NO_DRIVE_SYNC,
    space: "drive",
    syncing: true,
    pulling: BULK_PULLS,
  }),
}));

const { useBulkSync } = await import("../../src/drive/useBulkSync");

function blockedWith(dialog: object | null) {
  vi.stubGlobal("document", { querySelector: () => dialog });
  let blocked: boolean | undefined;

  function Drive() {
    blocked = useBulkSync("drive").blocked;

    return null;
  }

  renderToStaticMarkup(createElement(Drive));

  return blocked;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("a large sync", () => {
  it("hides the Drive while nothing is open", () => {
    expect(blockedWith(null)).toBe(true);
  });

  it("leaves an open file or dialog in place", () => {
    expect(blockedWith({})).toBe(false);
  });
});
