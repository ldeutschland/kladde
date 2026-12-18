import { describe, expect, it } from "vitest";
import { eachAtOnce } from "../../src/drive/atOnce";

const LIMIT = 3;
const ITEMS = 10;
const FAILING = 1;

function tick() {
  return new Promise((done) => setTimeout(done, 1));
}

describe("doing a bounded number of things at once", () => {
  it("never runs more than the limit and finishes every item", async () => {
    let running = 0;
    let most = 0;
    const done: number[] = [];

    await eachAtOnce(
      Array.from({ length: ITEMS }, (_, index) => index),
      LIMIT,
      async (item) => {
        running += 1;
        most = Math.max(most, running);
        await tick();
        running -= 1;
        done.push(item);
      },
    );

    expect(most).toBe(LIMIT);
    expect(done.sort((a, b) => a - b)).toEqual(
      Array.from({ length: ITEMS }, (_, index) => index),
    );
  });

  it("starts nothing new after a failure and waits for the running ones", async () => {
    const started: number[] = [];
    const finished: number[] = [];
    const work = eachAtOnce(
      Array.from({ length: ITEMS }, (_, index) => index),
      LIMIT,
      async (item) => {
        started.push(item);
        if (item === FAILING) throw Error("broken");
        await tick();
        finished.push(item);
      },
    );

    await expect(work).rejects.toThrow("broken");
    expect(started).toEqual([0, 1, 2]);
    expect(finished.sort()).toEqual([0, 2]);
  });

  it("does nothing for no items", async () => {
    await expect(eachAtOnce([], LIMIT, async () => undefined)).resolves.toBe(
      undefined,
    );
  });
});
