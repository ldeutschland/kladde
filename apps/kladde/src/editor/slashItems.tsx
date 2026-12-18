import type { ReactElement } from "react";
import { getDefaultReactSlashMenuItems } from "@blocknote/react";
import {
  filterSuggestionItems,
  getDefaultSlashMenuItems,
  type BlockNoteEditor,
} from "@blocknote/core";
import { SuggestionMenu } from "@blocknote/core/extensions";
import {
  CalendarDays,
  FileSymlink,
  FileText,
  Mic,
  PenLine,
  Sparkles,
  Table2,
} from "lucide-react";
import type { Entry, Notebook } from "../notebook/notebook";
import type { T, Word } from "../locale/locale";
import { CALLOUT_KINDS, insertCallout } from "./callouts";
import { insertDay, insertPageLink } from "./pageLinks";
import { localDay } from "./dateChip";

export interface SlashMenuProps {
  editor: BlockNoteEditor;
  book: Notebook;
  entry: Entry;
  t: T;
  open: (id: string) => void;
  record?: () => void;
  startInline?: (action?: Word) => void;
}

interface SlashItem {
  title: string;
  onItemClick: () => void;
  aliases?: string[];
  badge?: string;
  icon?: ReactElement;
}

const ICON_SIZE = 18;
const PAGE_TRIGGER = "[[";
const TEXT_BLOCKS = ["paragraph", "quote", "divider"];
const HEADINGS = [
  "heading",
  "heading_2",
  "heading_3",
  "heading_4",
  "heading_5",
  "heading_6",
  "toggle_heading",
  "toggle_heading_2",
  "toggle_heading_3",
];
const LIST_BLOCKS = [
  "bullet_list",
  "numbered_list",
  "check_list",
  "toggle_list",
];
const INSERTED_BLOCKS = ["table", "code_block", "emoji"];
const MEDIA_BLOCKS = ["image", "video", "audio", "file"];
const MORE_ALIASES: Record<string, string[]> = {
  paragraph: ["text"],
  quote: ["zitat", "quote"],
  divider: ["linie", "strich", "line"],
  bullet_list: ["punkte", "bullet"],
  check_list: ["todo", "to-do", "aufgabe", "task"],
  toggle_list: ["toggle", "klappliste"],
  toggle_heading: ["toggle"],
  toggle_heading_2: ["toggle"],
  toggle_heading_3: ["toggle"],
};
const KEY_SIGNS: Record<string, string> = { Alt: "⌥", Shift: "⇧" };
const AUDIO_ALIASES = [
  "audio",
  "aufnahme",
  "sprachnotiz",
  "diktat",
  "mikrofon",
  "voice",
  "record",
];

function shortcut(badge: string | undefined) {
  return badge
    ?.split("-")
    .map(
      (part) =>
        KEY_SIGNS[part] ?? (part.length === 1 ? part.toUpperCase() : part),
    )
    .join("");
}

function blockItems(editor: BlockNoteEditor) {
  const keys = getDefaultSlashMenuItems(editor).map((item) => item.key);
  const items = getDefaultReactSlashMenuItems(editor).map(
    (item, index): [string, SlashItem] => [
      keys[index],
      {
        title: item.title,
        onItemClick: item.onItemClick,
        aliases: [
          ...(item.aliases ?? []),
          ...(MORE_ALIASES[keys[index]] ?? []),
        ],
        badge: shortcut(item.badge),
        icon: item.icon,
      },
    ],
  );
  const known = new Map(items);

  return (wanted: string[]) => wanted.flatMap((key) => known.get(key) ?? []);
}

function aiItems({ t, startInline }: SlashMenuProps): SlashItem[] {
  if (!startInline) return [];

  return [
    {
      title: t("askAiShort"),
      icon: <Sparkles size={ICON_SIZE} />,
      aliases: ["ai", "ki", "ask", "fragen"],
      onItemClick: () => startInline(),
    },
    {
      title: t("continueText"),
      icon: <PenLine size={ICON_SIZE} />,
      aliases: ["ai", "ki", "continue", "weiter"],
      onItemClick: () => startInline("continueText"),
    },
  ];
}

function calloutItems({ editor, t }: SlashMenuProps): SlashItem[] {
  return CALLOUT_KINDS.map((kind) => ({
    title: t(kind.word),
    icon: <kind.Icon size={ICON_SIZE} />,
    aliases: ["callout", "hinweis", ...kind.aliases],
    onItemClick: () => insertCallout(editor, kind),
  }));
}

function dayItem({ editor, t }: SlashMenuProps): SlashItem {
  return {
    title: t("date"),
    icon: <CalendarDays size={ICON_SIZE} />,
    aliases: ["date", "datum", "heute", "today", "termin"],
    onItemClick: () => insertDay(editor, localDay()),
  };
}

function recordItems({ t, record }: SlashMenuProps): SlashItem[] {
  if (!record) return [];

  return [
    {
      title: t("audioNote"),
      icon: <Mic size={ICON_SIZE} />,
      aliases: AUDIO_ALIASES,
      onItemClick: record,
    },
  ];
}

function createChild(props: SlashMenuProps, kind: "page" | "database") {
  const { book, t } = props;
  const page = book.add(
    kind === "database" ? t("newDb") : "",
    kind,
    props.entry.id,
  );

  insertPageLink(props.editor, page.id);
  props.open(page.id);
}

function choosePage(editor: BlockNoteEditor) {
  editor.getExtension(SuggestionMenu)?.openSuggestionMenu(PAGE_TRIGGER, {
    deleteTriggerCharacter: true,
    ignoreQueryLength: true,
  });
}

function pageItems(props: SlashMenuProps): SlashItem[] {
  const { editor, t } = props;

  return [
    {
      title: t("link"),
      icon: <FileSymlink size={ICON_SIZE} />,
      aliases: ["link", "seitenlink", "verweis", "mention", "seite", "page"],
      onItemClick: () => choosePage(editor),
    },
    {
      title: t("child"),
      icon: <FileText size={ICON_SIZE} />,
      aliases: ["page", "seite", "unterseite", "subpage"],
      onItemClick: () => createChild(props, "page"),
    },
    {
      title: t("newDb"),
      icon: <Table2 size={ICON_SIZE} />,
      aliases: ["database", "datenbank", "table", "tabelle"],
      onItemClick: () => createChild(props, "database"),
    },
  ];
}

function sections(props: SlashMenuProps): [Word, SlashItem[]][] {
  const blocks = blockItems(props.editor);

  return [
    ["ai", aiItems(props)],
    ["slashText", blocks(TEXT_BLOCKS)],
    ["slashHeadings", blocks(HEADINGS)],
    ["slashLists", blocks(LIST_BLOCKS)],
    ["callouts", calloutItems(props)],
    ["slashInsert", [...blocks(INSERTED_BLOCKS), dayItem(props)]],
    ["slashMedia", [...blocks(MEDIA_BLOCKS), ...recordItems(props)]],
    ["pages", pageItems(props)],
  ];
}

export function slashItems(props: SlashMenuProps, query: string) {
  const items = sections(props).flatMap(([group, entries]) =>
    entries.map((item) => ({ ...item, group: props.t(group) })),
  );

  return filterSuggestionItems(items, query);
}
