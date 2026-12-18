import { describe, expect, it } from "vitest";
import {
  CENTERED,
  coverPosition,
  hiddenHeight,
  shiftedPosition,
} from "../../src/workspace/coverPosition";
import type { Page } from "../../src/notebook/notebook";

const BAND = { width: 800, height: 200 };

function pageAt(coverPosition: unknown) {
  return { coverPosition } as Page;
}

function image(naturalWidth: number, naturalHeight: number) {
  return {
    naturalWidth,
    naturalHeight,
    getBoundingClientRect: () => BAND,
  } as unknown as HTMLImageElement;
}

describe("cover position", () => {
  it("keeps a stored position from top to bottom and centers anything else", () => {
    for (const position of [0, 12.5, 100])
      expect(coverPosition(pageAt(position))).toBe(position);

    for (const position of [-1, 101, NaN, Infinity, "30", null, undefined])
      expect(coverPosition(pageAt(position))).toBe(CENTERED);
  });

  it("measures how much of a cover the band hides", () => {
    expect(hiddenHeight(image(1000, 1000))).toBe(600);
    expect(hiddenHeight(image(4000, 1000))).toBe(0);
    expect(hiddenHeight(image(0, 0))).toBe(0);
  });

  it("moves the visible part with the pointer and stops at the edges", () => {
    const hidden = 200;

    expect(shiftedPosition(CENTERED, 100, hidden)).toBe(0);
    expect(shiftedPosition(CENTERED, -50, hidden)).toBe(75);
    expect(shiftedPosition(10, 1000, hidden)).toBe(0);
    expect(shiftedPosition(90, -1000, hidden)).toBe(100);
    expect(shiftedPosition(30, 80, 0)).toBe(30);
  });
});
