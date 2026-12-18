import { describe, expect, it } from "vitest";
import {
  CACHE_CHOICES,
  checkedSettings,
  checkedUsage,
} from "../../src/drive/offlineSettings";

const GB = 1_000_000_000;

describe("offline settings", () => {
  it("reads well-formed settings from the native side", () => {
    expect(
      checkedSettings({
        mode: "marked",
        cache: 2 * GB,
        cellular: false,
        low_data: true,
      }),
    ).toEqual({
      mode: "marked",
      cache: 2 * GB,
      cellular: false,
      lowData: true,
    });
    expect(
      checkedSettings({
        mode: "all",
        cache: null,
        cellular: true,
        low_data: false,
      })?.cache,
    ).toBeNull();
  });

  it("refuses unknown modes and impossible cache sizes", () => {
    const base = { mode: "all", cache: 0, cellular: true, low_data: true };

    expect(checkedSettings(base)?.cache).toBe(0);
    expect(checkedSettings({ ...base, mode: "some" })).toBeNull();
    expect(checkedSettings({ ...base, cache: 1024 })).toBeNull();
    expect(checkedSettings({ ...base, cache: -1 })).toBeNull();
    expect(checkedSettings({ ...base, cellular: "yes" })).toBeNull();
    expect(checkedSettings("nonsense")).toBeNull();
  });

  it("reads the split between offline files and the cache", () => {
    expect(checkedUsage({ offline: 10, cached: 5, budget: null })).toEqual({
      offline: 10,
      cached: 5,
      budget: null,
    });
    expect(checkedUsage({ offline: 10, cached: -5, budget: null })).toBeNull();
    expect(checkedUsage({ offline: 10, cached: 5, budget: "x" })).toBeNull();
  });

  it("offers the cache sizes from the settings", () => {
    expect(CACHE_CHOICES).toEqual([1, 2, 5, 10, 25].map((size) => size * GB));
  });
});
