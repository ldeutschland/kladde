import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  dayOf,
  exportDay,
  localDay,
  renderDay,
} from "../../src/editor/dateChip";

interface FakeElement {
  tagName: string;
  className: string;
  title: string;
  textContent: string;
  value: string;
  dataset: Record<string, string>;
  children: FakeElement[];
  attributes: Map<string, string>;
  listeners: Map<string, () => void>;
  setAttribute: (name: string, value: string) => void;
  append: (...children: FakeElement[]) => void;
  addEventListener: (type: string, listener: () => void) => void;
}

const TODAY = new Date(2026, 11, 17, 10);
const LABEL = "Datum";

function fakeElement(tagName: string): FakeElement {
  const element: FakeElement = {
    tagName,
    className: "",
    title: "",
    textContent: "",
    value: "",
    dataset: {},
    children: [],
    attributes: new Map(),
    listeners: new Map(),
    setAttribute: (name, value) => element.attributes.set(name, value),
    append: (...children) => element.children.push(...children),
    addEventListener: (type, listener) => element.listeners.set(type, listener),
  };

  return element;
}

function chip(day: string, lang = "en", change?: (day: string) => void) {
  const rendered = renderDay(day, { lang, label: LABEL, change });

  return {
    dom: rendered.dom as unknown as FakeElement,
    show: rendered.show,
  };
}

function shown(day: string, lang = "en") {
  const { dom } = chip(day, lang);

  return { text: dom.children[1].textContent, when: dom.dataset.when };
}

function pick(field: FakeElement, value: string) {
  field.value = value;
  field.listeners.get("change")?.();
}

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(TODAY);
  vi.stubGlobal("document", { createElement: fakeElement });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe("days of date chips", () => {
  it("accepts only real calendar days written as year, month and day", () => {
    expect(dayOf("2026-02-28")).toBe("2026-02-28");
    expect(dayOf("2024-02-29")).toBe("2024-02-29");

    for (const value of [
      "2026-02-29",
      "2026-04-31",
      "2026-13-01",
      "2026-1-01",
      " 2026-12-17",
      "2026-12-17T00:00",
      "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f",
      "",
    ])
      expect(dayOf(value)).toBeNull();
  });

  it("takes today from the local calendar, also late in the evening", () => {
    vi.setSystemTime(new Date(2026, 11, 31, 23, 30));

    expect(localDay()).toBe("2026-12-31");
    expect(localDay(1)).toBe("2027-01-01");
    expect(localDay(-1)).toBe("2026-12-30");
  });
});

describe("date chips", () => {
  it("read as today, tomorrow or yesterday and as the full date further away", () => {
    expect(shown("2026-12-17")).toEqual({ text: "today", when: "today" });
    expect(shown("2026-12-18")).toEqual({ text: "tomorrow", when: "future" });
    expect(shown("2026-12-16")).toEqual({ text: "yesterday", when: "past" });
    expect(shown("2026-12-24")).toEqual({
      text: "December 24, 2026",
      when: "future",
    });
    expect(shown("2026-12-18", "de").text).toBe("morgen");
  });

  it("show the full date on hover and offer no picker when they cannot change", () => {
    const { dom } = chip("2026-12-18", "de");

    expect(dom.title).toBe("18. Dezember 2026");
    expect(dom.children.map((child) => child.className)).toEqual([
      "datechipicon",
      "datechiptext",
    ]);
  });

  it("read anew once the day has passed", () => {
    const { dom, show } = chip("2026-12-18");

    vi.setSystemTime(new Date(2026, 11, 18, 8));
    show();

    expect(dom.children[1].textContent).toBe("today");
    expect(dom.dataset.when).toBe("today");
  });

  it("take a different real day from the picker and ignore anything else", () => {
    const change = vi.fn();
    const field = chip("2026-12-17", "en", change).dom.children[2];

    expect(field.tagName).toBe("input");
    expect(field.attributes.get("aria-label")).toBe(LABEL);

    pick(field, "2026-12-17");
    pick(field, "2026-02-31");
    pick(field, "kladde:evil");
    pick(field, "2026-12-20");

    expect(change.mock.calls).toEqual([["2026-12-20"]]);
  });

  it("export as a time element with the full date", () => {
    const time = exportDay("2026-12-24", "en").dom as unknown as FakeElement;

    expect(time.tagName).toBe("time");
    expect(time.attributes.get("datetime")).toBe("2026-12-24");
    expect(time.textContent).toBe("December 24, 2026");
  });
});
