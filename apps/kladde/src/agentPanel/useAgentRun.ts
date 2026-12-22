import { clippedText } from "../notebook/clippedText";
import { driveForAi } from "../ai/driveTools";
import { useEffect, useRef, useState, type RefObject } from "react";
import type { Entry, Notebook, Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import { command } from "../platform/native";
import type { Ask } from "../ui/dialog";
import { AgentRun } from "../ai/AgentRun";
import { askForAi } from "../ai/approvals";
import { memoryAuto, pageText, roleContext, ROLE_BUDGETS } from "../ai/aiPages";
import { localDate } from "../database/rules";
import { aiReady, onDevice, type Policy } from "../ai/assistant";
import { failureText, stopAnyRun } from "../ai/localModel";
import { runAgentLoop, type LoopOutcome } from "./agentLoop";
import { runLocalAgentLoop } from "./localAgentLoop";
import { carriedPages, sendableHistory, sharedPages } from "./chatHistory";
import { storedThread } from "./chatStore";
import { effectiveMode } from "./modes";
import { savingMark, withMemory } from "./memoryMarks";
import type { AiView, Item } from "./types";
import type { ChatThread } from "./useChatThread";
import type { ComposerDraft } from "./useComposerDraft";
import type { PageAttachments } from "./usePageAttachments";
import type { ChatTemplates } from "./useChatTemplates";
import type { WebSearch } from "./useWebSearch";
import type { ReplyUndo } from "./useReplyUndo";
import type { ReplySaving } from "./useReplySaving";

const QUESTION_LENGTH = 8192;

export interface AgentRunOptions {
  book: Notebook;
  current: Entry | null;
  ask: Ask;
  t: T;
  lang: string;
  policy: Policy;
  mode: string;
  pageContext: Page | undefined;
  setView: (view: AiView) => void;
  composer: ComposerDraft;
  attachments: PageAttachments;
  templates: ChatTemplates;
  web: WebSearch;
  chat: ChatThread;
  undo: ReplyUndo;
  saving: ReplySaving;
}

async function promptContext(options: AgentRunOptions, task: AgentRun) {
  const { book, policy, mode, templates } = options;
  const [instructions, memories, template] = await Promise.all([
    roleContext(book, "instructions"),
    roleContext(book, "memory"),
    templates.active
      ? pageText(book, templates.active.id, ROLE_BUDGETS.template)
      : null,
  ]);
  const used = [...instructions, ...memories, ...(template ? [template] : [])];

  for (const page of used) task.shared.add(page.id);

  return {
    mode,
    web: policy.web_search,
    instructions,
    memories,
    template,
    memoryAuto: memoryAuto(book),
    today: localDate(),
  };
}

function runFailure(task: AgentRun, outcome: LoopOutcome, t: T) {
  if (task.stopped) return t("runStopped");
  if (!outcome.complete && !outcome.failure) return t("runIncomplete");

  return failureText(outcome.failure, t);
}

function finalReply(options: AgentRunOptions, run: FinishedRun): Item {
  const { task, outcome, sent } = run;
  const failure = runFailure(task, outcome, options.t);

  if (task.stopped && task.mode === "propose") task.changes.clear();

  return {
    role: "assistant",
    text: outcome.answer,
    steps: [...task.trace],
    cost: outcome.cost,
    error: failure || undefined,
    sources: outcome.sources,
    citations: task.citations,
    shared: sharedPages(task),
    carried: carriedPages(sent),
    local: onDevice(options.policy),
    changes: task.appliedChanges(),
  };
}

interface FinishedRun {
  task: AgentRun;
  outcome: LoopOutcome;
  sent: Item[];
  asked: Item[];
  chatId: string | null;
  question: string;
}

function finishedChat(options: AgentRunOptions, run: FinishedRun) {
  const { task, outcome } = run;
  const items = [...run.asked, finalReply(options, run)];
  const remember =
    outcome.complete && !task.stopped && memoryAuto(options.book);

  return {
    id: run.chatId,
    items,
    question: run.question,
    template: options.templates.active?.id ?? "",
    answer: outcome.answer,
    remember,
    onDevice: onDevice(options.policy),
    shown: remember ? withMemory(items, savingMark()) : items,
  };
}

function createTask(options: AgentRunOptions) {
  return new AgentRun(
    options.book,
    options.pageContext ? options.current : null,
    effectiveMode(options.mode, options.policy),
    askForAi(options.ask, options.t),
    options.policy.steps,
  );
}

function loopSettings(options: AgentRunOptions, task: AgentRun) {
  return {
    bookId: options.book.id,
    task,
    mode: options.mode,
    policy: options.policy,
    context: () => promptContext(options, task),
    web: options.web,
  };
}

type RunRef = RefObject<AgentRun | null>;
type ActiveRef = RefObject<string>;

function stopTask(running: RunRef, active: ActiveRef) {
  if (running.current) running.current.stopped = true;
  stopAnyRun(active.current);
}

function useStopOnLeave(book: Notebook, running: RunRef, active: ActiveRef) {
  useEffect(() => () => stopTask(running, active), [book]);
}

async function settledHistory(
  { book, saving }: AgentRunOptions,
  sending: RefObject<boolean>,
  history: Item[],
  chatId: string | null,
) {
  sending.current = true;

  try {
    await saving.pendingMemory();
    if (!chatId || !book.pages.has(chatId)) return history;
    const stored = await storedThread(book, chatId);

    return stored.length < history.length
      ? history
      : stored.slice(0, history.length);
  } finally {
    sending.current = false;
  }
}

async function isStored(book: Notebook) {
  const books = await command<[string, string][]>("spaces");

  return books.some(([id]) => id === book.id);
}

export function useAgentRun(options: AgentRunOptions) {
  const { book, policy, chat, composer, attachments } = options;
  const [busy, setBusy] = useState(false);
  const [run, setRun] = useState<AgentRun | null>(null);
  const running = useRef<AgentRun | null>(null);
  const active = useRef("");
  const sending = useRef(false);
  const ready = aiReady(policy);

  useStopOnLeave(book, running, active);

  function blocked() {
    if (busy || options.web.saving || options.undo.undoing >= 0) return true;

    return !!running.current || sending.current;
  }

  function begin() {
    composer.setDraft("");
    setBusy(true);
    options.undo.clearNote();
    const task = createTask(options);

    running.current = task;
    setRun(task);

    return task;
  }

  async function send(
    text: string,
    shown: Item[],
    chatId: string | null,
    pages: string[] = attachments.attached,
  ) {
    const question = clippedText(text.trim(), QUESTION_LENGTH);

    if (!question || blocked()) return;
    const history = await settledHistory(options, sending, shown, chatId);

    if (!ready) {
      composer.setDraft(question);
      options.setView("settings");

      return;
    }

    const task = begin();

    task.drive = await driveForAi();
    const sent = sendableHistory(history, task, onDevice(policy));
    const asked: Item[] = [...history, { role: "user", text: question }];
    const showReply = (reply: Item) => chat.showIfAlive([...asked, reply]);

    showReply({ role: "assistant", text: "" });
    const request = {
      ...loopSettings(options, task),
      question,
      history: sent,
      pages,
      active,
      show: (answer: string) =>
        showReply({ role: "assistant", text: answer, steps: [...task.trace] }),
    };
    const outcome = onDevice(policy)
      ? await runLocalAgentLoop({
          ...request,
          t: options.t,
          lang: options.lang,
        })
      : await runAgentLoop(request);

    running.current = null;
    if (!chat.alive.current && !(await isStored(book))) return;
    const finished = finishedChat(options, {
      task,
      outcome,
      sent,
      asked,
      chatId,
      question,
    });

    chat.showIfAlive(finished.shown);
    setBusy(false);
    await options.saving.save(finished);
  }

  return {
    busy,
    run,
    ready,
    forget: () => setRun(null),
    send,
    stop: () => stopTask(running, active),
  };
}

export type AgentRunState = ReturnType<typeof useAgentRun>;
