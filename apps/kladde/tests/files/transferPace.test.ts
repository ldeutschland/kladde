import { describe, expect, it } from "vitest";
import {
  NO_TRANSFERS,
  checkedOverview,
  paced,
  samePaces,
  secondsLeft,
  transferKey,
  type FileTransfer,
} from "../../src/files/transferPace";
import { formatDuration } from "../../src/drive/driveFormat";

const SPACE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const DOC = "00000001-6f1d-1c3e-2b7a-4c1e9b1a0f6f";

function upload(done: number, total = 1000): FileTransfer {
  return { space: SPACE, doc: DOC, direction: "up", done, total };
}

describe("transfer progress", () => {
  it("keeps only well-formed files from the native overview", () => {
    const overview = checkedOverview({
      files: [
        upload(10),
        { ...upload(10), direction: "sideways" },
        { ...upload(10), doc: "../etc" },
        { ...upload(10), done: 2000 },
        { ...upload(10), total: -1 },
        null,
      ],
      more: 3,
      done: 10,
      total: 1000,
      paused: true,
      problem: "full",
    });

    expect(overview).toEqual({
      files: [upload(10)],
      more: 3,
      done: 10,
      total: 1000,
      paused: true,
      problem: "full",
    });
    expect(checkedOverview({ problem: "<b>" }).problem).toBeNull();
    expect(checkedOverview("nonsense")).toEqual(NO_TRANSFERS);
    expect(checkedOverview({ files: "x", more: -2, paused: "yes" })).toEqual(
      NO_TRANSFERS,
    );
  });

  it("smooths the speed and estimates the time left", () => {
    const first = paced(new Map(), [upload(0)], 0);
    const second = paced(first, [upload(100)], 1000);
    const third = paced(second, [upload(300)], 2000);
    const key = transferKey(upload(0));

    expect(second.get(key)?.speed).toBe(100);
    expect(third.get(key)?.speed).toBeCloseTo(130);
    expect(secondsLeft(upload(300), third.get(key))).toBe(6);
    expect(secondsLeft(upload(300), first.get(key))).toBeNull();
    expect(secondsLeft(upload(1000), third.get(key))).toBeNull();
  });

  it("starts over when a file falls back or leaves the list", () => {
    const moving = paced(
      paced(new Map(), [upload(500)], 0),
      [upload(600)],
      1000,
    );
    const restarted = paced(moving, [upload(0)], 2000);

    expect(restarted.get(transferKey(upload(0)))?.speed).toBe(0);
    expect(paced(moving, [], 3000).size).toBe(0);
  });

  it("waits instead of guessing once a file stops moving", () => {
    const key = transferKey(upload(0));
    const moving = paced(paced(new Map(), [upload(0)], 0), [upload(100)], 1000);
    const paused = paced(moving, [upload(100)], 4000);
    const stalled = paced(paused, [upload(100)], 7000);
    const resumed = paced(stalled, [upload(150)], 8000);
    const fresh = paced(resumed, [upload(250)], 9000);

    expect(paused.get(key)).toBe(moving.get(key));
    expect(stalled.get(key)).toMatchObject({ speed: 0, stalled: true });
    expect(secondsLeft(upload(100), stalled.get(key))).toBeNull();
    expect(resumed.get(key)).toMatchObject({ speed: 0, stalled: false });
    expect(fresh.get(key)?.speed).toBe(100);
  });

  it("starts over after a long gap instead of averaging it in", () => {
    const key = transferKey(upload(0));
    const moving = paced(paced(new Map(), [upload(0)], 0), [upload(100)], 1000);
    const late = paced(moving, [upload(200)], 60_000);

    expect(late.get(key)).toMatchObject({ speed: 0, done: 200, at: 60_000 });
  });

  it("does not promise a time more than a week away", () => {
    const crawling = { at: 0, done: 0, speed: 0.001, stalled: false };

    expect(secondsLeft(upload(0, 1_000_000), crawling)).toBeNull();
  });

  it("tells whether a stall check changed anything", () => {
    const moving = paced(new Map(), [upload(0)], 0);

    expect(samePaces(moving, paced(moving, [upload(0)], 1000))).toBe(true);
    expect(samePaces(moving, paced(moving, [upload(0)], 9000))).toBe(false);
  });

  it("names the time left in the largest fitting unit", () => {
    const spaced = (text: string) => text.replace(/\s/g, " ");

    expect(spaced(formatDuration(42, "de"))).toBe("42 Sek.");
    expect(spaced(formatDuration(90, "de"))).toBe("2 Min.");
    expect(spaced(formatDuration(5400, "en"))).toBe("1.5 hr");
    expect(spaced(formatDuration(0.2, "en"))).toBe("1 sec");
  });
});
