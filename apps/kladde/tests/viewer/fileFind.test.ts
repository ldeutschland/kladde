import { describe, expect, it, vi } from "vitest";
import {
  ALL_PAGES,
  NOTHING_GATHERED,
  currentMatch,
  fileMatches,
  firstFrom,
  foundPages,
  gathered,
  pageMarks,
  searchRange,
  type FileMatch,
} from "../../src/viewer/fileFind";
import type { FoundBox } from "../../src/viewer/foundMarks";

const LINE: FoundBox = [0.1, 0.2, 0.3, 0.04];
const NEXT_LINE: FoundBox = [0.1, 0.25, 0.2, 0.04];
const MAX_MATCHES = 1000;
const MAX_PAGE = 100_000;

function match(page: number, ...boxes: FoundBox[]): FileMatch {
  return { page, boxes };
}

describe("matches from the backend", () => {
  it("keeps the page and the boxes of each match", () => {
    const answer = [
      { page: 0, boxes: [LINE, NEXT_LINE] },
      { page: 3, boxes: [] },
    ];

    expect(fileMatches(answer)).toEqual([match(0, LINE, NEXT_LINE), match(3)]);
  });

  it("drops matches without a small whole page number", () => {
    const answer = [
      { page: -1, boxes: [LINE] },
      { page: 1.5, boxes: [LINE] },
      { page: "2", boxes: [LINE] },
      { page: MAX_PAGE, boxes: [LINE] },
      { boxes: [LINE] },
      null,
      "page",
      { page: 4, boxes: [LINE] },
    ];

    expect(fileMatches(answer)).toEqual([match(4, LINE)]);
  });

  it("drops boxes that leave the page or have the wrong shape", () => {
    const boxes = [
      LINE,
      [0.1, 0.2, 0.3],
      [0.1, 0.2, 1.5, 0.04],
      [-0.1, 0.2, 0.3, 0.04],
      ["0.1", 0.2, 0.3, 0.04],
      NEXT_LINE,
    ];

    expect(fileMatches([{ page: 0, boxes }])).toEqual([
      match(0, LINE, NEXT_LINE),
    ]);
  });

  it("returns nothing for an answer that is not a list", () => {
    for (const answer of [null, undefined, {}, "matches", 3])
      expect(fileMatches(answer)).toEqual([]);
  });

  it("keeps at most a thousand matches", () => {
    const answer = Array.from({ length: MAX_MATCHES + 500 }, (_, page) => ({
      page,
      boxes: [LINE],
    }));

    expect(fileMatches(answer)).toHaveLength(MAX_MATCHES);
  });
});

describe("where finding starts", () => {
  const matches = [
    match(1, LINE),
    match(3, LINE),
    match(3, NEXT_LINE),
    match(7, LINE),
  ];

  it("starts at the first match on or after the page in view", () => {
    expect(firstFrom(matches, 0)).toBe(0);
    expect(firstFrom(matches, 2)).toBe(1);
    expect(firstFrom(matches, 3)).toBe(1);
    expect(firstFrom(matches, 4)).toBe(3);
  });

  it("starts over at the first match behind the last one", () => {
    expect(firstFrom(matches, 8)).toBe(0);
    expect(firstFrom([], 5)).toBe(0);
  });
});

describe("marks per page", () => {
  it("groups the boxes by page and sets the current match apart", () => {
    const marks = pageMarks(
      [match(0, LINE), match(2, LINE), match(2, NEXT_LINE)],
      2,
    );

    expect(marks.get(0)).toEqual({ boxes: [LINE], current: [] });
    expect(marks.get(2)).toEqual({ boxes: [LINE], current: [NEXT_LINE] });
    expect(marks.has(1)).toBe(false);
  });

  it("keeps every line of a match that wraps", () => {
    const marks = pageMarks([match(4, LINE, NEXT_LINE)], 0);

    expect(marks.get(4)).toEqual({ boxes: [], current: [LINE, NEXT_LINE] });
  });

  it("lists the page of a match that has no box", () => {
    expect(pageMarks([match(5)], 0).get(5)).toEqual({
      boxes: [],
      current: [],
    });
  });
});

describe("finding step by step", () => {
  const PAGES = 5;
  const STEP = 2;
  const nothing = { matches: [], next: 0, pages: 0 };

  function stepping(first: number) {
    return {
      matches: [{ page: first, boxes: [] }],
      next: first + STEP,
      pages: PAGES,
    };
  }

  it("reads a step only with whole page numbers within the limit", () => {
    expect(foundPages(stepping(0))).toEqual({
      matches: [match(0)],
      next: STEP,
      pages: PAGES,
    });

    for (const answer of [
      { ...stepping(0), next: -1 },
      { ...stepping(0), next: 1.5 },
      { ...stepping(0), pages: MAX_PAGE + 1 },
      { ...stepping(0), pages: "5" },
      null,
      "matches",
    ])
      expect(foundPages(answer)).toEqual(nothing);
  });

  it("asks for the pages after each step up to the end of the file", async () => {
    const ask = vi.fn(async (first: number) => stepping(first));
    const pages: number[] = [];
    const done = await searchRange(ask, 0, ALL_PAGES, (matches) => {
      pages.push(...matches.map((found) => found.page));

      return true;
    });

    expect(done).toBe(true);
    expect(ask.mock.calls).toEqual([
      [0, ALL_PAGES],
      [2, PAGES],
      [4, PAGES],
    ]);
    expect(pages).toEqual([0, 2, 4]);
  });

  it("stops once the term changed or the backend makes no progress", async () => {
    const changed = vi.fn(async (first: number) => stepping(first));
    const stuck = vi.fn(async () => ({ matches: [], next: 0, pages: PAGES }));
    const broken = vi.fn(async () => "oops");

    expect(await searchRange(changed, 0, ALL_PAGES, () => false)).toBe(false);
    expect(await searchRange(stuck, 0, ALL_PAGES, () => true)).toBe(true);
    expect(await searchRange(broken, 0, ALL_PAGES, () => true)).toBe(true);
    expect(changed).toHaveBeenCalledTimes(1);
    expect(stuck).toHaveBeenCalledTimes(1);
    expect(broken).toHaveBeenCalledTimes(1);
  });

  it("keeps the chosen match while matches from earlier pages arrive", () => {
    const later = gathered(NOTHING_GATHERED, [match(5), match(7)], false);
    const fresh = gathered(later, [match(1), match(2)], true);
    const stepped = gathered(
      { ...later, chosen: 1 },
      [match(1), match(2)],
      true,
    );
    const shown = (found: typeof fresh) => [...found.before, ...found.after];

    expect(shown(fresh)[currentMatch(fresh)]).toEqual(match(5));
    expect(shown(stepped)[currentMatch(stepped)]).toEqual(match(7));
    expect(currentMatch(gathered(NOTHING_GATHERED, [match(1)], true))).toBe(0);
  });

  it("gathers no more than the match limit", () => {
    const almost = gathered(
      NOTHING_GATHERED,
      Array.from({ length: MAX_MATCHES - 1 }, (_, page) => match(page)),
      false,
    );
    const full = gathered(almost, [match(1), match(2), match(3)], true);

    expect(full.before).toEqual([match(1)]);
    expect(gathered(full, [match(4)], false)).toBe(full);
  });
});
