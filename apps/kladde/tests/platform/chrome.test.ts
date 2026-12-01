import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const bridge = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
  stopped: 0,
}));

vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (name: string, handler: (event: { payload: unknown }) => void) => {
      bridge.handlers.set(name, handler);

      return () => void bridge.stopped++;
    },
  ),
}));

const { followScrollDirection, onChromeAction } =
  await import("../../src/platform/chrome");

const SCROLLER = ".phone .document";
const VIEW_HEIGHT = 800;
const CONTENT_HEIGHT = 4000;

type ScrollHandler = (event: { target: unknown }) => void;

class FakeElement {
  scrollTop = 0;
  scrollHeight = CONTENT_HEIGHT;
  clientHeight = VIEW_HEIGHT;

  constructor(private selector: string) {}

  matches(selectors: string) {
    return selectors.split(", ").includes(this.selector);
  }
}

function sendAction(payload: unknown) {
  bridge.handlers.get("chrome")!({ payload });
}

async function listening() {
  const handle = vi.fn();
  const stop = onChromeAction(handle);

  await vi.waitFor(() => expect(bridge.handlers.has("chrome")).toBe(true));

  return { handle, stop };
}

beforeEach(() => {
  bridge.handlers.clear();
  bridge.stopped = 0;
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("actions from the native bars", () => {
  it("passes on the known actions and menu picks", async () => {
    const { handle } = await listening();

    for (const action of ["home", "pages", "settings", "expand", "page:trash"])
      sendAction(action);
    expect(handle.mock.calls.map(([action]) => action)).toEqual([
      "home",
      "pages",
      "settings",
      "expand",
      "page:trash",
    ]);
  });

  it("drops anything else the native side might send", async () => {
    const { handle } = await listening();

    for (const payload of [
      "",
      "Home",
      "home ",
      "reload",
      "share:trash",
      "page:",
      "page:../trash",
      "page:child-database",
      "add:" + "a".repeat(33),
      "page:trash\n",
      5,
      null,
      { action: "home" },
      ["home"],
    ])
      sendAction(payload);
    expect(handle).not.toHaveBeenCalled();
  });

  it("stops passing on actions once stopped", async () => {
    const { handle, stop } = await listening();

    stop();
    sendAction("home");
    expect(handle).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(bridge.stopped).toBe(1));
  });
});

describe("compacting the tab bar while scrolling", () => {
  function setup() {
    let scrolled: ScrollHandler = () => {};

    vi.stubGlobal("HTMLElement", FakeElement);
    vi.stubGlobal("document", {
      addEventListener: (_name: string, handler: ScrollHandler) =>
        (scrolled = handler),
      removeEventListener: vi.fn(),
    });
    const change = vi.fn();
    const stop = followScrollDirection(change);
    const scroller = new FakeElement(SCROLLER);
    const scrollTo = (top: number, target = scroller) => {
      target.scrollTop = top;
      scrolled({ target });
    };

    return { change, stop, scrollTo };
  }

  it("compacts when scrolling down past the top and expands on the way up", () => {
    const { change, scrollTo } = setup();

    scrollTo(40);
    scrollTo(200);
    scrollTo(150);
    expect(change.mock.calls.map(([compact]) => compact)).toEqual([
      false,
      true,
      false,
    ]);
  });

  it("ignores small jitters, overscroll bounces and other scrolling areas", () => {
    const { change, scrollTo } = setup();

    scrollTo(500);
    change.mockClear();
    scrollTo(505);
    scrollTo(500);
    scrollTo(CONTENT_HEIGHT);
    scrollTo(CONTENT_HEIGHT + 300);
    scrollTo(100, new FakeElement(".sidebar"));
    expect(change.mock.calls.map(([compact]) => compact)).toEqual([true]);
  });

  it("stops listening once stopped", () => {
    const { stop } = setup();

    stop();
    expect(document.removeEventListener).toHaveBeenCalledWith(
      "scroll",
      expect.any(Function),
      { capture: true },
    );
  });
});
