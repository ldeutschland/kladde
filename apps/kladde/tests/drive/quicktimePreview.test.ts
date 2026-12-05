import { describe, expect, it } from "vitest";
import { previewKind } from "../../src/drive/previewKinds";
import type { DriveItem } from "../../src/drive/drive";

function video(name: string, type: string): DriveItem {
  return {
    id: "00000004-0000-4000-8000-000000000000",
    kind: "file",
    name,
    parent: null,
    size: 1_045_951_934,
    type,
    modified: 0,
    archived: null,
    revision: "00000005-0000-4000-8000-000000000000",
    aiExcluded: false,
  };
}

describe("QuickTime videos", () => {
  it("stream like other media however large they are", () => {
    expect(previewKind(video("Strand.mov", "video/quicktime"))).toBe("media");
    expect(previewKind(video("Strand.MOV", "video/quicktime"))).toBe("media");
  });

  it("need the QuickTime type to stream", () => {
    expect(previewKind(video("Strand.mov", "video/mp4"))).toBeNull();
    expect(
      previewKind(video("Strand.mov", "application/octet-stream")),
    ).toBeNull();
  });
});
