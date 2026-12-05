import { describe, expect, it } from "vitest";
import { revealInDrive, watchReveals } from "../../src/drive/driveSteps";

describe("revealing a file in the Drive", () => {
  it("hands a file found elsewhere to the Drive view once", () => {
    const id = crypto.randomUUID();
    const taken: string[] = [];

    revealInDrive(id);
    const stop = watchReveals((found) => taken.push(found));

    revealInDrive(id);
    stop();
    revealInDrive(id);

    expect(taken).toEqual([id, id]);
    const later = watchReveals((found) => taken.push(found));

    later();
    expect(taken).toEqual([id, id, id]);
  });

  it("ignores anything that is not an item id", () => {
    const taken: string[] = [];
    const stop = watchReveals((found) => taken.push(found));

    revealInDrive("../etc");
    revealInDrive("");
    stop();

    expect(taken).toEqual([]);
  });
});
