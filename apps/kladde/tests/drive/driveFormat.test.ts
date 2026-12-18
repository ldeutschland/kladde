import { describe, expect, it } from "vitest";
import { relativeDay } from "../../src/drive/driveFormat";

const NOW = new Date(2026, 11, 5, 14, 30).getTime();

describe("relative days", () => {
  it("names today and yesterday and dates older days", () => {
    expect(relativeDay(new Date(2026, 11, 5, 8).getTime(), NOW, "de")).toBe(
      "Heute",
    );
    expect(relativeDay(new Date(2026, 11, 4, 23).getTime(), NOW, "de")).toBe(
      "Gestern",
    );
    expect(relativeDay(new Date(2026, 11, 1).getTime(), NOW, "de")).toBe(
      "01.12.26",
    );
    expect(relativeDay(new Date(2026, 11, 4).getTime(), NOW, "en")).toBe(
      "Yesterday",
    );
    expect(relativeDay(0, NOW, "de")).toBe("");
  });
});
