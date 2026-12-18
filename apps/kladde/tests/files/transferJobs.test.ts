import { describe, expect, it } from "vitest";
import {
  NO_JOBS,
  checkedJobs,
  jobKey,
  type TransferJob,
} from "../../src/files/transferJobs";
import { checkedOverview } from "../../src/files/transferPace";

const SPACE = "6f1d1c3e-2b7a-4c1e-9b1a-0f6f3c2d1a00";
const DOC = "00000001-6f1d-1c3e-2b7a-4c1e9b1a0f6f";

function queued(changes: Partial<TransferJob> = {}): TransferJob {
  return {
    space: SPACE,
    doc: DOC,
    direction: "down",
    state: "queued",
    priority: 1,
    error: null,
    hold: null,
    ...changes,
  };
}

describe("transfer jobs", () => {
  it("keeps only well-formed jobs from the native list", () => {
    const jobs = checkedJobs({
      jobs: [
        queued({ hold: "wifi" }),
        { ...queued(), state: "cancelled" },
        { ...queued(), direction: "sideways" },
        { ...queued(), doc: "../etc" },
        { ...queued(), priority: 0 },
        { ...queued(), hold: "<b>" },
        null,
      ],
      more: 4,
    });

    expect(jobs).toEqual({
      jobs: [queued({ hold: "wifi" }), queued()],
      more: 4,
    });
  });

  it("keeps prefetching that waits for Low Power Mode to end", () => {
    expect(
      checkedJobs({ jobs: [queued({ priority: 2, hold: "power" })], more: 0 }),
    ).toEqual({
      jobs: [queued({ priority: 2, hold: "power" })],
      more: 0,
    });
  });

  it("keeps uploads that wait for their processing", () => {
    expect(
      checkedJobs({ jobs: [queued({ hold: "processing" })], more: 0 }),
    ).toEqual({
      jobs: [queued({ hold: "processing" })],
      more: 0,
    });
  });

  it("shortens errors and refuses broken lists", () => {
    const long = checkedJobs({
      jobs: [queued({ state: "failed", error: "x".repeat(500) })],
      more: -1,
    });

    expect(long.jobs[0].error).toHaveLength(200);
    expect(long.more).toBe(0);
    expect(checkedJobs("nonsense")).toEqual(NO_JOBS);
    expect(checkedJobs({ jobs: "x" })).toEqual(NO_JOBS);
  });

  it("caps the list at two hundred jobs", () => {
    const many = Array.from({ length: 250 }, () => queued());

    expect(checkedJobs({ jobs: many, more: 0 }).jobs).toHaveLength(200);
  });

  it("keys jobs like running transfers", () => {
    expect(jobKey(queued())).toBe(["down", SPACE, DOC].join(":"));
  });

  it("accepts the new waiting problems in the overview", () => {
    expect(checkedOverview({ problem: "network" }).problem).toBe("network");
    expect(checkedOverview({ problem: "device" }).problem).toBe("device");
  });
});
