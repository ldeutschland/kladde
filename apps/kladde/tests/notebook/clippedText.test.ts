import { describe, expect, it } from "vitest";
import { clippedText } from "../../src/notebook/clippedText";

const LIMIT = 5;
const EMOJI = "😀";
const REPLACEMENT = "�";

describe("clipped text", () => {
  it("keeps text within the limit as it is", () => {
    expect(clippedText("Notiz", LIMIT)).toBe("Notiz");
    expect(clippedText("abc" + EMOJI, LIMIT)).toBe("abc" + EMOJI);
    expect(clippedText("", LIMIT)).toBe("");
  });

  it("cuts at the limit without leaving half an emoji behind", () => {
    expect(clippedText("abcdefg", LIMIT)).toBe("abcde");
    expect(clippedText("abcd" + EMOJI, LIMIT)).toBe("abcd");
    expect(clippedText(EMOJI.repeat(3), LIMIT)).toBe(EMOJI.repeat(2));
  });

  it("replaces lone halves the text already carried", () => {
    expect(clippedText("a\uD83Db", LIMIT)).toBe("a" + REPLACEMENT + "b");
    expect(clippedText("\uDE00ab", LIMIT)).toBe(REPLACEMENT + "ab");
  });

  it("always gives text the native side accepts", () => {
    const text = "x" + EMOJI.repeat(6);

    for (let limit = 0; limit <= text.length; limit++) {
      const clipped = clippedText(text, limit);

      expect(clipped.isWellFormed()).toBe(true);
      expect(clipped.length).toBeLessThanOrEqual(limit);
    }
  });
});
