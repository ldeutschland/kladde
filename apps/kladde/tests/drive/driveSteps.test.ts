import { describe, expect, it } from "vitest";
import {
  DRIVE_ROOT,
  driveStep,
  folderOf,
  isDriveStep,
} from "../../src/drive/driveSteps";
import { formatBytes, formatDate } from "../../src/drive/driveFormat";

const FOLDER = "00000000-0000-4000-8000-00000000000a";

function size(bytes: number, lang: string) {
  return formatBytes(bytes, lang).replace(/\s/g, " ");
}

describe("drive steps", () => {
  it("name the drive root and its folders", () => {
    expect(isDriveStep(DRIVE_ROOT)).toBe(true);
    expect(driveStep(FOLDER)).toBe("drive:" + FOLDER);
    expect(folderOf(driveStep(FOLDER))).toBe(FOLDER);
    expect(folderOf(DRIVE_ROOT)).toBeNull();
  });

  it("refuse anything that is not exactly a drive step", () => {
    for (const step of [
      null,
      "",
      FOLDER,
      "drive",
      "drive:../x",
      "drive:" + FOLDER + "/x",
      "drive:" + FOLDER.toUpperCase(),
      "Drive:",
    ])
      expect(isDriveStep(step), String(step)).toBe(false);
    expect(folderOf("drive:../x")).toBeNull();
  });
});

describe("drive formatting", () => {
  it("shows sizes the way the Finder does", () => {
    expect(size(0, "en")).toBe("0 byte");
    expect(size(2_500, "en")).toBe("3 kB");
    expect(size(250_000, "de")).toBe("250 kB");
    expect(size(1_500_000_000, "de")).toBe("1,5 GB");
  });

  it("leaves an unknown time empty", () => {
    expect(formatDate(0, "de")).toBe("");
    expect(formatDate(Date.UTC(2026, 11, 5, 12), "de")).toContain("2026");
  });
});
