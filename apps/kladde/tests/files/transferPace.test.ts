import { describe, expect, it } from "vitest";
import {
  NO_TRANSFERS,
  checkedOverview,
  paced,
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

  it("names the time left in the largest fitting unit", () => {
    const spaced = (text: string) => text.replace(/\s/g, " ");

    expect(spaced(formatDuration(42, "de"))).toBe("42 Sek.");
    expect(spaced(formatDuration(90, "de"))).toBe("2 Min.");
    expect(spaced(formatDuration(5400, "en"))).toBe("1.5 hr");
    expect(spaced(formatDuration(0.2, "en"))).toBe("1 sec");
  });
});
