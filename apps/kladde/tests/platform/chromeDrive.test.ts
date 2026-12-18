import { describe, expect, it, vi } from "vitest";

const bridge = vi.hoisted(() => ({
  handlers: new Map<string, (event: { payload: unknown }) => void>(),
}));

vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(
    async (name: string, handler: (event: { payload: unknown }) => void) => {
      bridge.handlers.set(name, handler);

      return () => undefined;
    },
  ),
}));

const { onChromeAction } = await import("../../src/platform/chrome");

async function received(payloads: unknown[]) {
  const seen: unknown[] = [];
  const stop = onChromeAction((action) => seen.push(action));

  await Promise.resolve();
  for (const payload of payloads) bridge.handlers.get("chrome")?.({ payload });
  stop();

  return seen;
}

describe("Drive chrome actions", () => {
  it("lets the Drive tab and selection tools through", async () => {
    expect(
      await received(["drive", "tool:trash", "add:photos", "page:sortName"]),
    ).toEqual(["drive", "tool:trash", "add:photos", "page:sortName"]);
  });

  it("drops unknown tools and menus", async () => {
    expect(
      await received(["tool:../x", "tool:trash1", "drives", "other:x"]),
    ).toEqual([]);
  });
});
