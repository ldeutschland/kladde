import type { Notebook, Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import { ROLE_LABELS, exclusionSource, pageRole } from "../ai/aiPages";
import { isFixedAiPage } from "../ai/fixedAiPages";
import type { NativeMenuItem } from "../platform/chrome";
import type { QuickActions } from "./HomeView";
import type { PageMenuActions } from "./PageMenu";

export interface MenuEntry extends NativeMenuItem {
  run: () => void;
}

export interface PageMenuContext {
  book: Notebook;
  page: Page;
  t: T;
  aiOn: boolean;
  actions: PageMenuActions;
  chooseRole: () => void;
}

export function addMenuEntries(t: T, quick: QuickActions): MenuEntry[] {
  return [
    entry("page", t("newPage"), "doc.badge.plus", 0, quick.page),
    entry("capture", t("quickNote"), "square.and.pencil", 0, quick.capture),
    entry("voice", t("voiceNote"), "mic", 0, quick.voice),
    entry("database", t("newDb"), "tablecells", 0, quick.database),
    entry("clip", t("webClip"), "scissors", 0, quick.clipWeb),
    entry("photo", t("photo"), "camera", 0, quick.photo),
  ];
}

export function pageMenuEntries(menu: PageMenuContext): MenuEntry[] {
  return [
    ...layoutEntries(menu),
    ...editEntries(menu),
    ...createEntries(menu),
    ...aiEntries(menu),
    ...shareEntries(menu),
    ...trashEntries(menu),
  ];
}

function trashEntries({ book, page, t, actions }: PageMenuContext) {
  if (isFixedAiPage(book, page.id)) return [];

  return [
    {
      ...entry("trash", t("toTrash"), "trash", 5, () => actions.trash(page)),
      destructive: true,
    },
  ];
}

export function shownItems(entries: MenuEntry[]): NativeMenuItem[] {
  return entries.map((item) => ({
    id: item.id,
    title: item.title,
    symbol: item.symbol,
    group: item.group,
    checked: item.checked,
    destructive: item.destructive,
    disabled: item.disabled,
    subtitle: item.subtitle,
  }));
}

function entry(
  id: string,
  title: string,
  symbol: string,
  group: number,
  run: () => void,
): MenuEntry {
  return { id, title, symbol, group, run };
}

function layoutEntries({ book, t }: PageMenuContext): MenuEntry[] {
  const small = !!book.settings.get("small");

  return [
    {
      ...entry("small", t("small"), "textformat.size.smaller", 0, () =>
        book.settings.set("small", !small),
      ),
      checked: small,
    },
  ];
}

function editEntries({ book, page, t, actions }: PageMenuContext): MenuEntry[] {
  const entries = [
    entry("duplicate", t("duplicate"), "plus.square.on.square", 1, () =>
      actions.duplicate(page.id),
    ),
  ];

  if (page.kind === "row" || isFixedAiPage(book, page.id)) return entries;

  return [
    ...entries,
    entry("move", t("moveTo"), "arrow.turn.up.right", 1, () =>
      actions.move(page.id),
    ),
  ];
}

function createEntries({ page, t, actions }: PageMenuContext): MenuEntry[] {
  const entries: MenuEntry[] = [];

  if (page.kind === "page")
    entries.push(
      entry("child", t("child"), "doc.badge.plus", 2, () =>
        actions.create("page", page.id),
      ),
      entry("childDatabase", t("newDb"), "tablecells", 2, () =>
        actions.create("database", page.id),
      ),
    );
  if (page.kind !== "database")
    entries.push(entry("record", t("audioNote"), "mic", 2, actions.record));

  return entries;
}

function aiEntries(menu: PageMenuContext): MenuEntry[] {
  const { book, page, t, aiOn, chooseRole } = menu;

  if (!aiOn) return [];
  const role = pageRole(book, page);
  const exclusion = exclusionSource(book.pages, page.id);
  const exclude: MenuEntry = {
    ...entry(
      "exclude",
      t("aiExclude"),
      "eye.slash",
      3,
      () => void book.change(page.id, { aiExcluded: !page.aiExcluded }),
    ),
    checked: !!exclusion,
    disabled: !!exclusion && exclusion.id !== page.id,
  };

  if (page.kind !== "page" && page.kind !== "row") return [exclude];
  if (isFixedAiPage(book, page.id)) return [exclude];

  return [
    {
      ...entry("role", t("aiUseAs"), "brain", 3, chooseRole),
      subtitle: role ? t(ROLE_LABELS[role]) : undefined,
    },
    exclude,
  ];
}

function shareEntries({ page, t, actions }: PageMenuContext): MenuEntry[] {
  const entries: MenuEntry[] = [];

  if (page.kind !== "database")
    entries.push(
      entry("find", t("findInPage"), "magnifyingglass", 4, actions.find),
    );

  return [
    ...entries,
    entry("history", t("history"), "clock.arrow.circlepath", 4, () =>
      actions.history(page.id),
    ),
    entry("share", t("shareFile"), "square.and.arrow.up", 4, () =>
      actions.export(page),
    ),
  ];
}
