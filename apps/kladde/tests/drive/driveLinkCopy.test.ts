import { describe, expect, it } from "vitest";
import {
  checkedLinks,
  escapedText,
  linkMarkup,
} from "../../src/drive/driveLinkCopy";

const ID = "4b3a7f4e-7a4c-4f1e-9d2b-0c1d2e3f4a5b";
const SPACE = "7c1d9e2f-3a4b-4c5d-8e6f-7a8b9c0d1e2f";

describe("copied Drive links", () => {
  it("escape the file name and keep the link address", () => {
    expect(linkMarkup(ID, `<img src=x onerror="alert(1)">&'`)).toBe(
      `<a href="kladde:${ID}">&lt;img src=x onerror=&quot;alert(1)&quot;&gt;&amp;&#39;</a>`,
    );
    expect(() => linkMarkup('x" onclick="y', "a")).toThrow();
    expect(escapedText("Bericht.pdf")).toBe("Bericht.pdf");
  });
});

describe("pages linking a Drive file", () => {
  it("keep well-formed entries only", () => {
    const valid = { id: ID, space: SPACE, title: "Plan" };

    expect(
      checkedLinks([
        valid,
        { ...valid, id: "x" },
        { ...valid, space: 7 },
        { ...valid, title: "x".repeat(3000) },
        null,
      ]),
    ).toEqual([valid]);
    expect(checkedLinks({ id: ID })).toEqual([]);
  });
});
