import {
  SuggestionMenuController,
  getDefaultReactSlashMenuItems,
} from "@blocknote/react";
import { filterSuggestionItems, type BlockNoteEditor } from "@blocknote/core";
import { FileText, Mic, PenLine, Sparkles, Table2 } from "lucide-react";
import type { Entry, Notebook } from "../notebook/notebook";
import type { T, Word } from "../locale/locale";
import { CALLOUT_KINDS, insertCallout } from "./callouts";
import { insertDay, insertPageLink, pageSuggestions } from "./pageLinks";
import { localDay } from "./dateChip";

const ICON_SIZE = 18;
const AUDIO_ALIASES = [
  "audio",
  "aufnahme",
  "sprachnotiz",
  "diktat",
  "mikrofon",
  "voice",
  "record",
];

export interface SuggestionMenusProps {
  editor: BlockNoteEditor;
  book: Notebook;
  entry: Entry;
  t: T;
  open: (id: string) => void;
  record?: () => void;
  startInline?: (action?: Word) => void;
}

function createChild(props: SuggestionMenusProps, kind: "page" | "database") {
  const { book, t } = props;
  const page = book.add(
    kind === "database" ? t("newDb") : "",
    kind,
    props.entry.id,
  );

  insertPageLink(props.editor, page.id);
  props.open(page.id);
}

function aiItems({ t, startInline }: SuggestionMenusProps) {
  if (!startInline) return [];

  return [
    {
      title: t("askAiShort"),
      group: t("ai"),
      icon: <Sparkles size={ICON_SIZE} />,
      aliases: ["ai", "ki", "ask", "fragen"],
      onItemClick: () => startInline(),
    },
    {
      title: t("continueText"),
      group: t("ai"),
      icon: <PenLine size={ICON_SIZE} />,
      aliases: ["ai", "ki", "continue", "weiter"],
      onItemClick: () => startInline("continueText"),
    },
  ];
}

function recordItems({ t, record }: SuggestionMenusProps) {
  if (!record) return [];

  return [
    {
      title: t("audioNote"),
      subtext: t("audioNoteHint"),
      group: t("workspace"),
      icon: <Mic size={ICON_SIZE} />,
      aliases: AUDIO_ALIASES,
      onItemClick: record,
    },
  ];
}

function calloutItems({ editor, t }: SuggestionMenusProps) {
  return CALLOUT_KINDS.map((kind) => ({
    title: t(kind.word),
    group: t("callouts"),
    icon: <kind.Icon size={ICON_SIZE} />,
    aliases: ["callout", "hinweis", ...kind.aliases],
    onItemClick: () => insertCallout(editor, kind),
  }));
}

function workspaceItems(props: SuggestionMenusProps) {
  const { t } = props;

  return [
    {
      title: t("child"),
      group: t("workspace"),
      icon: <FileText size={ICON_SIZE} />,
      aliases: ["page", "seite", "unterseite"],
      onItemClick: () => createChild(props, "page"),
    },
    {
      title: t("newDb"),
      group: t("workspace"),
      icon: <Table2 size={ICON_SIZE} />,
      aliases: ["database", "datenbank", "table", "tabelle"],
      onItemClick: () => createChild(props, "database"),
    },
  ];
}

function slashItems(props: SuggestionMenusProps, query: string) {
  return filterSuggestionItems(
    [
      ...aiItems(props),
      ...getDefaultReactSlashMenuItems(props.editor),
      ...calloutItems(props),
      ...recordItems(props),
      ...workspaceItems(props),
    ],
    query,
  );
}

function dayItems({ editor, t }: SuggestionMenusProps, query: string) {
  return filterSuggestionItems(
    [
      {
        title: t("today"),
        aliases: ["today", "heute", "date", "datum"],
        onItemClick: () => insertDay(editor, localDay()),
      },
      {
        title: t("tomorrow"),
        aliases: ["tomorrow", "morgen", "date", "datum"],
        onItemClick: () => insertDay(editor, localDay(1)),
      },
    ],
    query,
  );
}

export function SuggestionMenus(props: SuggestionMenusProps) {
  const { editor, book, t } = props;
  const mentions = (query: string) => pageSuggestions(editor, book, t, query);

  return (
    <>
      <SuggestionMenuController
        triggerCharacter="/"
        getItems={async (query) => slashItems(props, query)}
      />
      <SuggestionMenuController
        triggerCharacter="@"
        getItems={async (query) => [
          ...mentions(query),
          ...dayItems(props, query),
        ]}
      />
      <SuggestionMenuController
        triggerCharacter="[["
        getItems={async (query) => mentions(query)}
      />
    </>
  );
}
