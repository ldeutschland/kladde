import { describe, expect, it } from "vitest";
import {
  overallSecondsLeft,
  overallShare,
  overallSpeed,
} from "../../src/drive/transferSummary";
import {
  MAX_SECONDS_LEFT,
  NO_TRANSFERS,
  nextPace,
  paced,
  transferKey,
  type FileTransfer,
  type Overview,
  type Pace,
} from "../../src/files/transferPace";

const SPACE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const FIRST = "00000001-6f1d-1c3e-2b7a-4c1e9b1a0f6f";
const SECOND = "00000002-6f1d-1c3e-2b7a-4c1e9b1a0f6f";

function upload(doc: string, done: number, total: number): FileTransfer {
  return { space: SPACE, doc, direction: "up", done, total };
}

function batch(done: number, total: number, changes: Partial<Overview> = {}) {
  return { ...NO_TRANSFERS, done, total, ...changes };
}

function moving(speed: number): Pace {
  return { at: 0, done: 0, speed, stalled: false };
}

describe("the share of the whole batch", () => {
  it("is empty without a batch and never runs past full", () => {
    expect(overallShare(NO_TRANSFERS)).toBe(0);
    expect(overallShare(batch(250, 1000))).toBe(0.25);
    expect(overallShare(batch(1200, 1000))).toBe(1);
  });
});

describe("the speed of the whole batch", () => {
  it("counts only while the batch moves", () => {
    expect(overallSpeed(batch(0, 1000), moving(100))).toBe(100);
    expect(overallSpeed(batch(0, 1000), undefined)).toBe(0);
    expect(overallSpeed(batch(0, 1000, { paused: true }), moving(100))).toBe(0);
    expect(
      overallSpeed(batch(0, 1000), { ...moving(100), stalled: true }),
    ).toBe(0);
  });

  it("estimates the time left from what the whole batch still has to send", () => {
    expect(overallSecondsLeft(batch(300, 1000), moving(100))).toBe(7);
    expect(overallSecondsLeft(batch(1000, 1000), moving(100))).toBeNull();
    expect(
      overallSecondsLeft(batch(300, 1000, { paused: true }), moving(100)),
    ).toBeNull();
    expect(overallSecondsLeft(batch(300, 1000), undefined)).toBeNull();
    expect(
      overallSecondsLeft(batch(0, (MAX_SECONDS_LEFT + 1) * 100), moving(100)),
    ).toBeNull();
  });

  it("keeps its pace when the next round sends other files", () => {
    const firstRound = [upload(FIRST, 100, 100)];
    const nextRound = [upload(SECOND, 200, 1000)];
    const filePaces = paced(paced(new Map(), firstRound, 0), nextRound, 1000);
    const wholePace = nextPace(nextPace(undefined, 0, 0), 300, 1000);
    const overview = batch(300, 1100, { files: nextRound });

    expect(filePaces.get(transferKey(nextRound[0]))?.speed).toBe(0);
    expect(overallSpeed(overview, wholePace)).toBe(300);
    expect(overallSecondsLeft(overview, wholePace)).toBe(3);
  });
});
