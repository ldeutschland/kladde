import { describe, expect, it } from "vitest";
import { countWords, readingMinutes } from "../../src/notebook/wordCount";

const PAGE = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
const WORDS_PER_MINUTE = 200;

describe("word count", () => {
  it("counts words and numbers but no punctuation or Markdown marks", () => {
    expect(countWords("Es kostet 12,50 € – oder?", "de")).toBe(4);
    expect(countWords("# Titel\n\n- **eins**\n- _zwei_", "de")).toBe(3);
    expect(countWords("", "de")).toBe(0);
  });

  it("counts the text of links but not where they lead", () => {
    const text = `[Reise](kladde:${PAGE}) und [Wetter](https://example.org/a/b/c)`;

    expect(countWords(text, "de")).toBe(3);
  });

  it("finds words in languages written without spaces", () => {
    expect(countWords("今日は良い天気です", "ja")).toBeGreaterThan(1);
  });
});

describe("reading time", () => {
  it("rounds to whole minutes and never shows less than one", () => {
    expect(readingMinutes(0)).toBe(1);
    expect(readingMinutes(WORDS_PER_MINUTE * 1.5 - 1)).toBe(1);
    expect(readingMinutes(WORDS_PER_MINUTE * 1.5)).toBe(2);
    expect(readingMinutes(WORDS_PER_MINUTE * 5)).toBe(5);
  });
});
