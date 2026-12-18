import { describe, expect, it } from "vitest";
import {
  blockIdOf,
  isValidLink,
  linkedBlock,
  linkedPage,
  pageLink,
  pagesLinkedIn,
} from "../../src/notebook/links";

const PAGE = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
const BLOCK = "Ab_9-z";
const LONGEST_BLOCK = "b".repeat(64);

const id = (n: number) =>
  `00000000-0000-4000-8000-${n.toString(16).padStart(12, "0")}`;

describe("page links", () => {
  it("keeps at most as many distinct links as the store accepts", () => {
    const text = Array.from({ length: 5000 }, (_, n) => `kladde:${id(n)}`)
      .concat(`kladde:${id(1)}`)
      .join(" ");
    const links = pagesLinkedIn(text);

    expect(links).toHaveLength(4096);
    expect(new Set(links).size).toBe(4096);
    expect(links[0]).toBe(id(0));
  });
});

describe("links to a single block", () => {
  it("writes the block after the page and reads both back", () => {
    expect(pageLink(PAGE)).toBe("kladde:" + PAGE);
    expect(pageLink(PAGE, BLOCK)).toBe(`kladde:${PAGE}#${BLOCK}`);
    expect(linkedBlock(pageLink(PAGE, BLOCK))).toEqual({
      page: PAGE,
      block: BLOCK,
    });
    expect(linkedBlock(`kladde://${PAGE.toUpperCase()}/#${BLOCK}`)).toEqual({
      page: PAGE,
      block: BLOCK,
    });
  });

  it("keeps page links and block links apart", () => {
    expect(linkedPage(pageLink(PAGE, BLOCK))).toBeNull();
    expect(linkedBlock(pageLink(PAGE))).toBeNull();
  });

  it("refuses block ids that are empty, too long or carry other characters", () => {
    const refused = [
      `kladde:${PAGE}#`,
      `kladde:${PAGE}#${LONGEST_BLOCK}b`,
      `kladde:${PAGE}#a b`,
      `kladde:${PAGE}#<img>`,
      `kladde:${PAGE}#a#b`,
      `kladde:${PAGE}#a/../b`,
      `kladde:not-a-page#${BLOCK}`,
      `https://example.org/#${BLOCK}`,
    ];

    for (const href of refused) expect(linkedBlock(href)).toBeNull();
    expect(blockIdOf(LONGEST_BLOCK)).toBe(LONGEST_BLOCK);
    expect(blockIdOf(LONGEST_BLOCK + "b")).toBe("");
    expect(blockIdOf("a\"onclick='x'")).toBe("");
  });

  it("counts block links as valid links but not malformed ones", () => {
    expect(isValidLink(pageLink(PAGE, BLOCK))).toBe(true);
    expect(isValidLink(`kladde:${PAGE}#a b`)).toBe(false);
    expect(isValidLink("javascript:alert(1)")).toBe(false);
  });
});
