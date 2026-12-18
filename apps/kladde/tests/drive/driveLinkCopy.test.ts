import { afterEach, describe, expect, it, vi } from "vitest";
import {
  checkedLinks,
  copyPageLink,
  escapedText,
  linkMarkup,
} from "../../src/drive/driveLinkCopy";

const ID = "4b3a7f4e-7a4c-4f1e-9d2b-0c1d2e3f4a5b";
const SPACE = "7c1d9e2f-3a4b-4c5d-8e6f-7a8b9c0d1e2f";

function stubbedClipboard() {
  const writeText = vi.fn(async () => undefined);

  vi.stubGlobal("navigator", { clipboard: { writeText } });

  return writeText;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("copied Drive links", () => {
  it("escape the file name and keep the link address", () => {
    expect(linkMarkup(ID, `<img src=x onerror="alert(1)">&'`)).toBe(
      `<a href="kladde:${ID}">&lt;img src=x onerror=&quot;alert(1)&quot;&gt;&amp;&#39;</a>`,
    );
    expect(() => linkMarkup('x" onclick="y', "a")).toThrow();
    expect(escapedText("Bericht.pdf")).toBe("Bericht.pdf");
  });
});

describe("copied block links", () => {
  it("copy the page with the block it points to", async () => {
    const writeText = stubbedClipboard();

    await copyPageLink(ID.toUpperCase(), "block_7-a", "Plan");

    expect(writeText).toHaveBeenCalledWith(`kladde:${ID}#block_7-a`);
  });

  it("refuse page or block ids that could leave the link", async () => {
    const writeText = stubbedClipboard();

    await expect(copyPageLink("x", "block", "Plan")).rejects.toThrow(
      "Invalid link",
    );
    await expect(copyPageLink(ID, 'a" onclick="b', "Plan")).rejects.toThrow(
      "Invalid link",
    );
    await expect(copyPageLink(ID, "", "Plan")).rejects.toThrow("Invalid link");
    await expect(copyPageLink(ID, "x".repeat(65), "Plan")).rejects.toThrow(
      "Invalid link",
    );
    expect(writeText).not.toHaveBeenCalled();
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
