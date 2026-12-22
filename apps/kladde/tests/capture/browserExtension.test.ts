import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

const POPUP = readFileSync(
  new URL("../../browser-extension/popup.js", import.meta.url),
  "utf8",
);

type Listener = (event?: unknown) => void;

function element(dataset: Record<string, string> = {}) {
  const listeners = new Map<string, Listener>();

  return {
    dataset,
    disabled: false,
    value: "",
    textContent: "",
    focus: () => {},
    addEventListener: (name: string, listener: Listener) =>
      listeners.set(name, listener),
    fire: (name: string, event?: unknown) => listeners.get(name)!(event),
  };
}

function popup(answer: string) {
  const status = element();
  const note = element();
  const button = element({ kind: "article" });
  const sendMessage = vi.fn(async () => answer);
  const close = vi.fn();

  runInNewContext(POPUP, {
    chrome: {
      i18n: { getMessage: (key: string) => key, getUILanguage: () => "de" },
      runtime: { sendMessage },
    },
    document: {
      documentElement: {},
      getElementById: (id: string) => (id === "status" ? status : note),
      querySelectorAll: (selector: string) =>
        selector.startsWith("button") ? [button] : [],
    },
    setTimeout: (done: () => void) => done(),
    window: { close },
  });

  return { status, button, note, sendMessage, close };
}

const ENTER = { key: "Enter", metaKey: true };

describe("the popup of the browser extension", () => {
  it("saves a page once, however often it is asked to", async () => {
    const { button, note, sendMessage, close } = popup("ok");

    button.fire("click");
    note.fire("keydown", ENTER);
    await vi.waitFor(() => expect(close).toHaveBeenCalled());
    note.fire("keydown", ENTER);

    expect(sendMessage).toHaveBeenCalledTimes(1);
    expect(button.disabled).toBe(true);
  });

  it("can be used again after a failure", async () => {
    const { status, button, sendMessage } = popup("offline");

    button.fire("click");
    await vi.waitFor(() => expect(status.textContent).toBe("error_offline"));
    expect(button.disabled).toBe(false);
    button.fire("click");
    expect(sendMessage).toHaveBeenCalledTimes(2);
  });
});
