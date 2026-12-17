import { describe, expect, it, vi } from "vitest";

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(() => Promise.resolve()),
}));

const { checkedFinderStatus } = await import("../../src/drive/finderStatus");

describe("the Finder status", () => {
  it("reads a complete answer", () => {
    expect(
      checkedFinderStatus({
        available: true,
        enabled: true,
        allowed: false,
        evictDays: 90,
      }),
    ).toEqual({
      available: true,
      enabled: true,
      allowed: false,
      evictDays: 90,
    });
  });

  it("falls back to thirty days for an unknown choice", () => {
    const status = { available: true, enabled: true, allowed: true };

    expect(checkedFinderStatus(status)?.evictDays).toBe(30);
    expect(checkedFinderStatus({ ...status, evictDays: 12 })?.evictDays).toBe(
      30,
    );
    expect(checkedFinderStatus({ ...status, evictDays: 0 })?.evictDays).toBe(0);
  });

  it("refuses an answer without the basic flags", () => {
    expect(checkedFinderStatus(null)).toBeNull();
    expect(checkedFinderStatus({ available: "yes", enabled: true })).toBeNull();
  });
});
