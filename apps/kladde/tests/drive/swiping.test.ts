import { describe, expect, it } from "vitest";
import { dragged, locked, resting } from "../../src/drive/swiping";

const BOTH = { leading: 80, trailing: 160 };

describe("row swipes", () => {
  it("locks to the axis that moved first", () => {
    expect(locked(4, 2)).toBeNull();
    expect(locked(20, 5)).toBe("horizontal");
    expect(locked(5, 20)).toBe("vertical");
    expect(locked(-15, 12)).toBe("horizontal");
  });

  it("never drags past the actions", () => {
    expect(dragged(200, BOTH)).toBe(80);
    expect(dragged(-400, BOTH)).toBe(-160);
    expect(dragged(30, { leading: 0, trailing: 160 })).toBe(0);
  });

  it("rests open past half the actions and closed before", () => {
    expect(resting(41, BOTH)).toBe(80);
    expect(resting(39, BOTH)).toBe(0);
    expect(resting(-81, BOTH)).toBe(-160);
    expect(resting(-79, BOTH)).toBe(0);
    expect(resting(60, { leading: 0, trailing: 160 })).toBe(0);
  });
});
