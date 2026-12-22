import { beforeEach, describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { AgentRunOptions } from "../../src/agentPanel/useAgentRun";
import { testSpace } from "../support/agentFixture";

const native = vi.hoisted(() => ({ books: [] as [string, string][] }));
const loop = vi.hoisted(() => ({ meanwhile: () => {} }));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(async () => native.books),
}));
vi.mock("../../src/ai/driveTools", async (importOriginal) => ({
  ...(await importOriginal<object>()),
  driveForAi: async () => null,
}));
vi.mock("../../src/agentPanel/agentLoop", () => ({
  runAgentLoop: vi.fn(async () => {
    loop.meanwhile();

    return {
      answer: "Halbe Antwort",
      cost: 0,
      failure: "",
      complete: false,
      sources: [],
    };
  }),
}));

const { useAgentRun } = await import("../../src/agentPanel/useAgentRun");

function setUp() {
  const { book } = testSpace();
  const alive = { current: true };
  const save = vi.fn<AgentRunOptions["saving"]["save"]>(async () => {});
  const options = {
    book,
    current: null,
    ask: async () => null,
    t: (word: string) => word,
    lang: "de",
    policy: { enabled: true, model: "m", budget: 1, steps: 5 },
    mode: "auto",
    setView: () => {},
    composer: { setDraft: () => {} },
    attachments: { attached: [] },
    templates: { active: null },
    web: { saving: false },
    chat: { alive, showIfAlive: () => {} },
    undo: { undoing: -1, clearNote: () => {} },
    saving: { save, pendingMemory: () => null },
  } as unknown as AgentRunOptions;
  let send: ReturnType<typeof useAgentRun>["send"] | undefined;

  function Panel() {
    send = useAgentRun(options).send;

    return null;
  }

  renderToStaticMarkup(createElement(Panel));

  loop.meanwhile = () => {
    alive.current = false;
  };

  return { save, ask: () => send!("Frage", [], null) };
}

beforeEach(() => {
  native.books = [];

  loop.meanwhile = () => {};
});

describe("Closing the AI panel during an answer", () => {
  it("still keeps the chat", async () => {
    const { save, ask } = setUp();

    native.books = [["space", "Notizbuch"]];
    await ask();

    expect(save.mock.calls[0]?.[0].items.map((item) => item.text)).toEqual([
      "Frage",
      "Halbe Antwort",
    ]);
  });

  it("writes nothing into a notebook that was deleted", async () => {
    const { save, ask } = setUp();

    native.books = [["other", "Anderes"]];
    await ask();

    expect(save).not.toHaveBeenCalled();
  });
});
