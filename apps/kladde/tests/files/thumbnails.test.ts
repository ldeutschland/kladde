import { describe, expect, it, vi } from "vitest";

const pending: ((value: unknown) => void)[] = [];
const failing = new Set<string>();

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(
    (_name: string, args: { file: string }) =>
      new Promise((resolve, reject) => {
        if (failing.has(args.file)) reject(new Error("Unavailable"));
        else pending.push(resolve);
      }),
  ),
}));

const native = await import("../../src/platform/native");
const { checkedThumbnail, loadThumbnail } =
  await import("../../src/files/thumbnails");

function source(file: string) {
  return { space: "s", doc: "d", file };
}

async function settled() {
  await new Promise((done) => setTimeout(done, 0));
}

describe("thumbnails", () => {
  it("accept only a page count with base64 jpeg data", () => {
    expect(checkedThumbnail([2, "QUJD"])).toEqual([2, "QUJD"]);
    expect(checkedThumbnail([1, 'x" onerror="'])).toBeNull();
    expect(checkedThumbnail([1, ""])).toBeNull();
    expect(checkedThumbnail([-1, "QUJD"])).toBeNull();
    expect(checkedThumbnail(["2", "QUJD"])).toBeNull();
    expect(checkedThumbnail(null)).toBeNull();
    expect(checkedThumbnail([1, "QUJD", 3])).toBeNull();
  });

  it("load at most three at once and share one load per file", async () => {
    const loads = ["a", "b", "c", "d", "a"].map((file) =>
      loadThumbnail("drive_thumbnail", source(file)),
    );

    await settled();
    expect(native.command).toHaveBeenCalledTimes(3);
    pending.shift()?.([1, "QUFB"]);
    await settled();
    expect(native.command).toHaveBeenCalledTimes(4);
    while (pending.length) pending.shift()?.([1, "QkJC"]);

    const results = await Promise.all(loads);

    expect(results[0]).toEqual([1, "QUFB"]);
    expect(results[4]).toBe(results[0]);
    expect(results[3]).toEqual([1, "QkJC"]);
  });

  it("forget a failed load so the next try asks again", async () => {
    failing.add("broken");
    expect(await loadThumbnail("drive_thumbnail", source("broken"))).toBeNull();
    failing.delete("broken");
    const retried = loadThumbnail("drive_thumbnail", source("broken"));

    await settled();
    pending.shift()?.([1, "Q0ND"]);
    expect(await retried).toEqual([1, "Q0ND"]);
  });
});
