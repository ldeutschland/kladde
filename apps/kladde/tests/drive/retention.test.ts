import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { retentionOf } from "../../src/drive/retention";

interface Fixture {
  cases: { case: string; retention?: unknown; expected: unknown }[];
}

const FIXTURE: Fixture = JSON.parse(
  readFileSync(
    new URL(
      "../../../../crates/kladde-store/tests/fixtures/drive_retention.json",
      import.meta.url,
    ),
    "utf8",
  ),
);

describe("version retention", () => {
  it.each(FIXTURE.cases)("reads $case like the store", (fixture) => {
    const value = "retention" in fixture ? fixture.retention : undefined;

    expect(retentionOf(value)).toEqual(fixture.expected);
  });

  it("refuses arrays and prototype tricks", () => {
    expect(retentionOf([30, 20])).toBeNull();
    expect(retentionOf(Object.create({ days: 30, max: 20 }))).toBeNull();
  });
});
