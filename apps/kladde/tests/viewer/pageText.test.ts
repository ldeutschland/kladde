import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const hook = vi.hoisted(() => ({
  text: null as unknown,
  stop: undefined as (() => void) | void,
}));

vi.mock("react", () => ({
  useState: () => [
    hook.text,
    (next: unknown) => {
      hook.text = next;
    },
  ],
  useEffect: (effect: () => (() => void) | void) => {
    hook.stop = effect();
  },
}));
vi.mock("../../src/platform/native", () => ({ command: vi.fn() }));

const { command } = await import("../../src/platform/native");
const { usePageText } = await import("../../src/viewer/pageText");

const SETTLE_MS = 300;
const LINE = { t: "Erste Zeile", b: [0.1, 0.2, 0.5, 0.03] };
const EMPTY = { rotation: 0, lines: [] };
const asked = vi.mocked(command);

function source(file: string) {
  return { space: "space", doc: "doc", file };
}

function watch(file: string, index = 0, wanted = true) {
  hook.text = null;

  return usePageText(source(file), index, wanted);
}

async function read(file: string, answer: unknown, index = 0) {
  asked.mockImplementation(async () => answer);
  watch(file, index);
  await vi.advanceTimersByTimeAsync(SETTLE_MS);

  return hook.text;
}

beforeEach(() => {
  vi.useFakeTimers();
  asked.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("text of PDF pages", () => {
  it("is asked for only once scrolling settled and only while wanted", async () => {
    asked.mockImplementation(async () => ({ r: 0, l: [LINE] }));

    expect(watch("settle", 0, false)).toBeNull();
    watch("settle", 3);
    await vi.advanceTimersByTimeAsync(SETTLE_MS - 1);
    expect(asked).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(1);
    expect(asked).toHaveBeenCalledExactlyOnceWith("page_text", {
      ...source("settle"),
      index: 3,
    });

    watch("left", 0);
    hook.stop?.();
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(asked).toHaveBeenCalledTimes(1);
  });

  it("keeps only well-formed lines and known rotations from the native answer", async () => {
    const lines = [
      LINE,
      { t: 5, b: LINE.b },
      { t: "drei Seiten", b: [0, 0, 1] },
      { t: "kein Wert", b: [0, NaN, 1, 1] },
      { t: "Text als Zahl", b: [0, "1", 1, 1] },
      null,
    ];

    expect(await read("clean", { r: 90, l: lines })).toEqual({
      rotation: 90,
      lines: [LINE],
    });
    expect(await read("skewed", { r: 45, l: [LINE] })).toEqual({
      rotation: 0,
      lines: [LINE],
    });
    expect(await read("broken", { r: 180, l: "lines" })).toEqual({
      rotation: 180,
      lines: [],
    });
    expect(await read("nothing", null)).toEqual(EMPTY);
  });

  it("is kept per page and asked again after a failed load", async () => {
    await read("kept", { r: 0, l: [LINE] });
    await read("kept", { r: 0, l: [] });
    await read("kept", { r: 0, l: [] }, 1);
    expect(asked).toHaveBeenCalledTimes(2);

    asked.mockReset();
    asked.mockRejectedValueOnce(Error("locked"));
    watch("failing");
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(hook.text).toEqual(EMPTY);
    expect(await read("failing", { r: 0, l: [LINE] })).toEqual({
      rotation: 0,
      lines: [LINE],
    });
  });
});
