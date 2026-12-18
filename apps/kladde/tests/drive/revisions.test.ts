import { readFileSync } from "node:fs";
import * as Y from "yjs";
import { describe, expect, it } from "vitest";
import { FILE_PART_BYTES } from "../../src/files/attachments";
import {
  MAX_REVISIONS,
  fileState,
  recordRevision,
  revisionOf,
  stateOf,
  validName,
} from "../../src/drive/revisions";
import type { Entry } from "../../src/notebook/notebook";

interface Case {
  case: string;
  revisions: {
    id: string;
    base: string | null;
    at: number;
    dropped?: boolean;
  }[];
  heads: string[];
  current: string | null;
}

const CASES: Case[] = JSON.parse(
  readFileSync(
    new URL(
      "../../../../crates/kladde-store/tests/fixtures/drive_heads.json",
      import.meta.url,
    ),
    "utf8",
  ),
);
const HASH = "a".repeat(64);
const PART = "00000000-0000-4000-8000-0000000000aa";

function fields(overrides: Record<string, unknown> = {}) {
  return {
    name: "Bericht.pdf",
    type: "application/pdf",
    size: 10,
    parts: [PART],
    sha256: [HASH],
    base: null,
    at: 1_700_000_000_000,
    modified: 1_700_000_000_000,
    ...overrides,
  };
}

function entry(): Entry {
  return { id: crypto.randomUUID(), doc: new Y.Doc(), rev: 0, kind: "file" };
}

describe("drive revisions", () => {
  it("agree with the store on heads and the current revision", () => {
    for (const shared of CASES) {
      const revisions = shared.revisions.flatMap(
        ({ id, base, at, dropped }) =>
          revisionOf(id, fields({ base, at, dropped })) ?? [],
      );
      const state = stateOf(revisions);

      expect([...state.heads].sort(), shared.case).toEqual(shared.heads);
      expect(state.current?.id ?? null, shared.case).toBe(shared.current);
      expect(state.conflict, shared.case).toBe(shared.heads.length > 1);
    }
  });

  it("refuse the same malformed revisions as the store", () => {
    const broken = [
      { name: "ordner/datei.pdf" },
      { name: "datei‮fdp.exe" },
      { name: "zeile\nzwei" },
      { name: "x".repeat(256) },
      { type: "text/html; charset=utf-8" },
      { size: 2 * FILE_PART_BYTES },
      { size: -1 },
      { sha256: ["kurz"] },
      { at: -5 },
      { parts: undefined },
    ];

    for (const change of broken)
      expect(revisionOf(crypto.randomUUID(), fields(change))).toBeNull();
    expect(revisionOf(PART, fields({ base: PART }))).toBeNull();
  });

  it("record a new revision on top of the current one", () => {
    const file = entry();
    const first = recordRevision(
      file,
      { parts: [PART], sha256: [HASH] },
      { name: "a.txt", type: "text/plain", size: 5, modified: 1 },
      null,
    );
    const second = recordRevision(
      file,
      { parts: [crypto.randomUUID()], sha256: [HASH] },
      { name: "a.txt", type: "text/plain", size: 6, modified: 2 },
      first.id,
    );
    const state = fileState(file);

    expect(state.current?.id).toBe(second.id);
    expect(state.heads).toEqual([second.id]);
    expect(state.revisions.map((revision) => revision.id)).toContain(first.id);
  });

  it("never record a revision the store would refuse", () => {
    const file = entry();

    expect(() =>
      recordRevision(
        file,
        { parts: [PART], sha256: [HASH] },
        { name: "../böse", type: "", size: 5, modified: 1 },
        null,
      ),
    ).toThrow();
    expect(file.doc.getMap("files").size).toBe(0);
  });

  it("read at most the bounded history", () => {
    const file = entry();

    for (let n = 0; n <= MAX_REVISIONS; n++)
      file.doc.getMap("files").set(crypto.randomUUID(), fields());

    expect(fileState(file).revisions.length).toBe(MAX_REVISIONS);
  });

  it("accept ordinary names and refuse hidden characters", () => {
    expect(validName("Rechnung März 2026.pdf")).toBe(true);
    expect(validName("")).toBe(false);
    expect(validName("a⁦b")).toBe(false);
  });
});
