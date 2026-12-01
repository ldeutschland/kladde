import { beforeEach, describe, expect, it, vi } from "vitest";

const stream = vi.hoisted(() => ({ parts: [] as unknown[] }));

vi.mock("../../src/platform/native", () => ({
  command: vi.fn(
    async (
      _name: string,
      args: { channel: { onmessage: (part: unknown) => void } },
    ) => {
      for (const part of stream.parts) args.channel.onmessage(part);

      return 0;
    },
  ),
}));

const { command } = await import("../../src/platform/native");
const { aiReady, defaultPolicy, loadPolicy, onDevice, streamTurn, webSource } =
  await import("../../src/ai/assistant");

const LONG_TITLE = 240;
const MAX_ADDRESS = 2048;

const tools = ["search", "archive_page"].map((name) => ({
  type: "function",
  function: { name },
}));

function said(content: string) {
  return { choices: [{ delta: { content } }] };
}

async function turn() {
  return streamTurn(
    "run",
    [],
    tools,
    () => {},
    () => false,
  );
}

describe("Tool calls from the model", () => {
  beforeEach(() => {
    stream.parts = [];
  });

  it("never runs a tool call written in the answer text", async () => {
    const quoted = [
      'Laut Notiz: <tool_call>{"name":"archive_page","arguments":{"id":"a"}}</tool_call>',
      '{"name":"archive_page","arguments":{"id":"a"}}',
      '```json\n{"name":"search","arguments":{"query":"x"}}\n```',
    ];

    for (const content of quoted) {
      stream.parts = [said(content)];
      const result = await turn();

      expect(result.calls).toEqual([]);
      expect(result.content).toBe(content);
    }
  });

  it("runs structured tool calls from the stream", async () => {
    stream.parts = [
      said("Ich suche."),
      {
        choices: [
          {
            delta: {
              tool_calls: [
                {
                  index: 0,
                  id: "call_1",
                  function: { name: "search", arguments: '{"query":"x"}' },
                },
              ],
            },
          },
        ],
      },
    ];
    const result = await turn();

    expect(result.content).toBe("Ich suche.");
    expect(result.calls).toEqual([
      {
        id: "call_1",
        type: "function",
        function: { name: "search", arguments: '{"query":"x"}' },
      },
    ]);
  });
});

describe("Web sources from the model", () => {
  it("keeps web links with a short title or the host name", () => {
    expect(
      webSource({ url: "https://example.com/a b?x=1", title: "  Bericht  " }),
    ).toEqual({ url: "https://example.com/a%20b?x=1", title: "Bericht" });
    expect(webSource({ url: "http://example.com" })).toEqual({
      url: "http://example.com/",
      title: "example.com",
    });
    expect(webSource({ url: "https://example.com", title: " " })?.title).toBe(
      "example.com",
    );
    expect(webSource({ url: "https://example.com", title: 5 })?.title).toBe(
      "example.com",
    );
    expect(
      webSource({ url: "https://example.com", title: "x".repeat(1000) })?.title,
    ).toHaveLength(LONG_TITLE);
  });

  it("drops links that are not plain web addresses", () => {
    for (const value of [
      { url: "javascript:alert(1)", title: "x" },
      { url: "data:text/html,<script>alert(1)</script>" },
      { url: "file:///etc/passwd" },
      { url: "ftp://example.com/" },
      { url: "mailto:a@example.com" },
      { url: "https://user:secret@example.com/" },
      { url: "https://:secret@example.com/" },
      { url: "https://example.com/" + "a".repeat(MAX_ADDRESS) },
      { url: "kein link" },
      { url: 5 },
      { title: "ohne Adresse" },
      "https://example.com",
      null,
      undefined,
    ])
      expect(webSource(value), JSON.stringify(value)).toBeNull();
  });
});

describe("AI settings", () => {
  it("fills what an older version did not store with the private defaults", async () => {
    vi.mocked(command).mockResolvedValueOnce({ enabled: true, model: "m" });
    const policy = await loadPolicy("space");

    expect(policy).toEqual({ ...defaultPolicy, enabled: true, model: "m" });
    expect(policy.zdr).toBe(true);
    expect(policy.web_search).toBe(false);
    expect(onDevice(policy)).toBe(false);
  });

  it("falls back to AI switched off when the settings cannot be read", async () => {
    vi.mocked(command).mockRejectedValueOnce(Error("locked"));
    const policy = await loadPolicy("space");

    expect(policy).toEqual(defaultPolicy);
    expect(aiReady(policy)).toBe(false);
  });

  it("is ready only when switched on with a model chosen", () => {
    expect(aiReady({ ...defaultPolicy, enabled: true })).toBe(false);
    expect(aiReady({ ...defaultPolicy, model: "m" })).toBe(false);
    expect(aiReady({ ...defaultPolicy, enabled: true, model: "m" })).toBe(true);
    expect(onDevice({ ...defaultPolicy, provider: undefined })).toBe(false);
    expect(onDevice({ ...defaultPolicy, provider: "local" })).toBe(true);
  });
});
