import { describe, expect, it } from "vitest";
import type { Notebook } from "../../src/notebook/notebook";
import type { T } from "../../src/locale/locale";
import {
  defaultSearchMode,
  indexPercent,
  searchMode,
  searchesBy,
  semanticLabel,
  setDefaultSearchMode,
  toggledMode,
  type SearchMode,
  type SemanticStatus,
} from "../../src/search/semantic";

const t = ((key: string) => key) as T;

function status(overrides: Partial<SemanticStatus> = {}): SemanticStatus {
  return {
    supported: true,
    enabled: true,
    paused: false,
    installed: true,
    phase: "ready",
    done: 10,
    total: 10,
    passages: 5,
    failure: "",
    ...overrides,
  };
}

function bookWith(stored?: unknown) {
  const settings = new Map<string, unknown>();

  if (stored !== undefined) settings.set("searchMode", stored);

  return { settings, book: { settings } as unknown as Notebook };
}

describe("choosing how to search", () => {
  it("searches by words only while meaning search is unavailable", () => {
    for (const unavailable of [
      null,
      status({ supported: false }),
      status({ enabled: false }),
      status({ installed: false }),
    ])
      expect(searchMode(unavailable, "meaning", "meaning")).toBe("words");
  });

  it("follows the mode chosen for this search over the notebook's preference", () => {
    expect(searchMode(status(), "words", "meaning")).toBe("words");
    expect(searchMode(status({ phase: "indexing" }), "meaning", "both")).toBe(
      "meaning",
    );
  });

  it("adds words to a preferred meaning search until its index is usable", () => {
    expect(searchMode(status(), null, "meaning")).toBe("meaning");
    expect(searchMode(status({ phase: "waiting" }), null, "meaning")).toBe(
      "meaning",
    );
    for (const unfinished of [
      status({ phase: "indexing" }),
      status({ phase: "paused" }),
      status({ phase: "failed" }),
      status({ passages: 0 }),
    ])
      expect(searchMode(unfinished, null, "meaning")).toBe("both");
    expect(searchMode(status({ phase: "indexing" }), null, "words")).toBe(
      "words",
    );
  });

  it("switches one way off or on but never both off", () => {
    expect(toggledMode("both", "words")).toBe("meaning");
    expect(toggledMode("both", "meaning")).toBe("words");
    expect(toggledMode("words", "meaning")).toBe("both");
    expect(toggledMode("meaning", "words")).toBe("both");
    expect(toggledMode("words", "words")).toBe("words");
    expect(toggledMode("meaning", "meaning")).toBe("meaning");
  });

  it("tells which ways a mode searches", () => {
    expect(searchesBy("both", "words")).toBe(true);
    expect(searchesBy("both", "meaning")).toBe(true);
    expect(searchesBy("words", "meaning")).toBe(false);
    expect(searchesBy("meaning", "meaning")).toBe(true);
  });
});

describe("the notebook's preferred search mode", () => {
  it("falls back to both for missing or unknown synced values", () => {
    for (const stored of [undefined, "", "Words", "all", 1, null, {}])
      expect(defaultSearchMode(bookWith(stored).book)).toBe("both");
    expect(defaultSearchMode(bookWith("meaning").book)).toBe("meaning");
  });

  it("stores only known modes", () => {
    const { settings, book } = bookWith("words");

    setDefaultSearchMode(book, "everything" as SearchMode);
    expect(settings.get("searchMode")).toBe("words");
    setDefaultSearchMode(book, "meaning");
    expect(settings.get("searchMode")).toBe("meaning");
  });
});

describe("index progress", () => {
  it("counts whole percent and treats an empty notebook as done", () => {
    expect(indexPercent(status({ done: 1, total: 3 }))).toBe(33);
    expect(indexPercent(status({ done: 0, total: 0 }))).toBe(100);
    expect(indexPercent(status({ done: 199, total: 200 }))).toBe(99);
  });

  it("shows the percentage only while indexing or paused", () => {
    expect(
      semanticLabel(status({ phase: "indexing", done: 1, total: 4 }), t),
    ).toBe("semanticIndexing · 25 %");
    expect(
      semanticLabel(status({ phase: "paused", done: 3, total: 4 }), t),
    ).toBe("semanticPaused · 75 %");
    expect(semanticLabel(status({ phase: "ready" }), t)).toBe("semanticReady");
    expect(semanticLabel(status({ phase: "failed" }), t)).toBe(
      "semanticFailed",
    );
  });
});
