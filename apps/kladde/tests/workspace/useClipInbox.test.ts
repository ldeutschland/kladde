import { beforeEach, describe, expect, it, vi } from "vitest";

const native = vi.hoisted(() => ({
  confirm: true,
  calls: [] as [string, unknown][],
}));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async (name: string, args: unknown) => {
    native.calls.push([name, args]);
    if (name === "clip_inbox_preview")
      return {
        kind: "link",
        title: "Bank",
        url: "https://bank.example/login",
        confirm: native.confirm,
      };

    return undefined;
  }),
}));

const clipper = vi.hoisted(() => ({ imported: [] as string[] }));

vi.mock("../../src/capture/clipper", () => ({
  importInboxItem: vi.fn(async (book: { id: string }) => {
    clipper.imported.push(book.id);
    await new Promise((done) => setTimeout(done));

    return { id: "row" };
  }),
}));

const { approveClip, receiveClip } =
  await import("../../src/workspace/useClipInbox");
const t = (key: string) =>
  key === "clipConfirmDetail" ? "{title} · {url}" : key;

beforeEach(() => {
  native.confirm = true;
  native.calls = [];
  clipper.imported = [];
});

function inbox(space: string, live = () => true) {
  return {
    book: { id: space, pages: new Map() },
    t,
    ask: async () => "yes",
    retries: new Map(),
    receiving: { current: false },
    live,
    toast: () => {},
    open: () => {},
  } as never;
}

describe("clips from the browser extension", () => {
  it("are only taken after the person says yes", async () => {
    const ask = vi.fn(async () => "yes");

    expect(await approveClip({ t, ask } as never, "c1")).toBe(true);
    expect(ask).toHaveBeenCalledWith("clipConfirm", undefined, {
      detail: "Bank · https://bank.example/login",
      action: "apply",
    });
    expect(native.calls.map(([name]) => name)).toEqual(["clip_inbox_preview"]);
  });

  it("are discarded when the question is cancelled", async () => {
    const ask = vi.fn(async () => null);

    expect(await approveClip({ t, ask } as never, "c1")).toBe(false);
    expect(native.calls).toContainEqual([
      "finish_clip_inbox_item",
      { id: "c1" },
    ]);
  });

  it("are filed once when the notebook changes during the import", async () => {
    await Promise.all([
      receiveClip(inbox("first"), "c1"),
      receiveClip(inbox("second"), "c1"),
    ]);
    expect(clipper.imported).toEqual(["first"]);
  });

  it("wait for the next notebook when this one was closed during the question", async () => {
    await receiveClip(
      inbox("closed", () => false),
      "c1",
    );
    expect(clipper.imported).toEqual([]);
  });

  it("need no question when they come from the share sheet", async () => {
    const ask = vi.fn(async () => null);

    native.confirm = false;
    expect(await approveClip({ t, ask } as never, "c1")).toBe(true);
    expect(ask).not.toHaveBeenCalled();
  });
});
