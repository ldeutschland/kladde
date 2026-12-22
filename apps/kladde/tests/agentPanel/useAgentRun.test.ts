import { beforeEach, describe, expect, it, vi } from "vitest";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import type { AgentRunOptions } from "../../src/agentPanel/useAgentRun";
import type { AiChange } from "../../src/ai/aiUndo";
import type { Item } from "../../src/agentPanel/types";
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

const { runAgentLoop } = await import("../../src/agentPanel/agentLoop");
const { useAgentRun } = await import("../../src/agentPanel/useAgentRun");
const { writeThread } = await import("../../src/agentPanel/chatStore");

function setUp(pendingMemory: () => Promise<void> | null = () => null) {
  const { book, add } = testSpace();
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
    saving: { save, pendingMemory },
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

  return {
    save,
    book: Object.assign(book, { change: async () => {} }),
    add,
    ask: (shown: Item[] = [], chat: string | null = null) =>
      send!("Frage", shown, chat),
  };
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

describe("A follow-up question", () => {
  const asked: Item = { role: "user", text: "Merk dir Tee" };
  const answer: Item = { role: "assistant", text: "Gemerkt" };

  it("keeps the memory note the answer before got in the meantime", async () => {
    const memory = {
      state: "saved" as const,
      page: "memory",
      added: ["Mag Tee"],
      removed: [],
      cost: 0,
      error: "",
    };
    const setup = setUp(() =>
      writeThread(setup.book, "chat", [asked, { ...answer, memory }]),
    );

    setup.add("chat", "chat", null);
    native.books = [["space", "Notizbuch"]];
    await setup.ask([asked, answer], "chat");
    const [saved] = setup.save.mock.calls[0]!;

    expect(saved.items.map((item) => item.text)).toEqual([
      "Merk dir Tee",
      "Gemerkt",
      "Frage",
      "Halbe Antwort",
    ]);
    expect(saved.items[1]?.memory).toEqual(memory);
  });

  it("never loses questions the stored chat does not have yet", async () => {
    const setup = setUp();

    setup.add("chat", "chat", null);
    native.books = [["space", "Notizbuch"]];
    await setup.ask([asked, answer], "chat");

    expect(setup.save.mock.calls[0]?.[0].items).toHaveLength(4);
  });
});

describe("The chat before a question", () => {
  const secret: Item[] = [
    { role: "user", text: "Was steht im Tagebuch?" },
    { role: "assistant", text: "Ein Geheimnis", shared: ["diary"] },
  ];
  const later: Item[] = [
    { role: "user", text: "Und kürzer?" },
    { role: "assistant", text: "Geheim", carried: ["diary"] },
  ];
  const harmless: Item[] = [
    { role: "user", text: "Wie spät ist es?" },
    { role: "assistant", text: "Zehn Uhr", shared: ["plan"], carried: [] },
  ];

  async function sentHistory(shown: Item[], aiExcluded: boolean) {
    const setup = setUp();

    setup.add("plan", "page", null);
    setup.add("diary", "page", null, { aiExcluded });
    native.books = [["space", "Notizbuch"]];
    vi.mocked(runAgentLoop).mockClear();
    await setup.ask(shown);

    return {
      sent: vi.mocked(runAgentLoop).mock.calls[0]![0].history,
      kept: setup.save.mock.calls[0]![0].items,
    };
  }

  it("is sent without answers from pages excluded in the meantime", async () => {
    const shown = [...secret, ...later, ...harmless];
    const { sent, kept } = await sentHistory(shown, true);

    expect(sent).toEqual(harmless);
    expect(kept.slice(0, -2)).toEqual(shown);
  });

  it("is sent whole while its pages are allowed", async () => {
    const shown = [...secret, ...later, ...harmless];
    const { sent, kept } = await sentHistory(shown, false);

    expect(sent).toEqual(shown);
    expect(kept.at(-1)?.carried).toEqual(["diary", "plan"]);
  });

  it("treats older answers as based on everything before them", async () => {
    const older: Item[] = [
      { role: "user", text: "Und kürzer?" },
      { role: "assistant", text: "Geheim", shared: [] },
    ];
    const { sent } = await sentHistory([...secret, ...older], true);

    expect(sent).toEqual([]);
  });

  it("withholds an answer about a page the AI wrote and the user excluded", async () => {
    const change = { id: "diary", created: true } as AiChange;
    const written: Item[] = [
      { role: "user", text: "Schreib mir ein Tagebuch" },
      { role: "assistant", text: "Erledigt", carried: [], changes: [change] },
    ];

    const [asked, reply] = written;
    const undone = [asked, { ...reply, undone: true }];

    expect((await sentHistory(written, true)).sent).toEqual([]);
    expect((await sentHistory(undone, true)).sent).toEqual([]);
    expect((await sentHistory(written, false)).sent).toEqual(written);
  });

  it("withholds answers whose page list is cut off once a page is excluded", async () => {
    const shared = Array.from({ length: 500 }, () => "plan");
    const wide: Item[] = [
      { role: "user", text: "Was gibt es alles?" },
      { role: "assistant", text: "Viel", shared, carried: [] },
    ];

    const older: Item[] = [
      { role: "user", text: "Und kürzer?" },
      { role: "assistant", text: "Wenig", shared: [] },
    ];

    expect((await sentHistory([...wide, ...older], true)).sent).toEqual([]);
    expect((await sentHistory(wide, false)).sent).toEqual(wide);
  });

  it("keeps answers of the on-device model away from a provider", async () => {
    const local: Item[] = [
      { role: "user", text: "Fasse zusammen" },
      { role: "assistant", text: "Nur für dieses Gerät", local: true },
    ];
    const { sent } = await sentHistory([...local, ...harmless], false);

    expect(sent).toEqual(harmless);
  });
});
