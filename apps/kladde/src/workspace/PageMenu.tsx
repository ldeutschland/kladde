import {
  ALargeSmall,
  AppWindow,
  Brain,
  Copy,
  CornerUpRight,
  Download,
  EyeOff,
  FilePlus,
  History,
  Mic,
  MoveHorizontal,
  Pencil,
  Printer,
  Search,
  Share,
  Star,
  Table2,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { Notebook, Page } from "../notebook/notebook";
import { countWords, readingMinutes } from "../notebook/wordCount";
import type { T } from "../locale/locale";
import { Popover, listKeys } from "../ui/dialog";
import { ROLE_LABELS, exclusionSource, pageRole } from "../ai/aiPages";
import { useAiOn } from "../ai/aiSwitch";
import { isFixedAiPage } from "../ai/fixedAiPages";
import { since } from "./since";

export interface PageMenuActions {
  openTab: (target: string) => void;
  duplicate: (target: string) => void;
  chooseRole: () => void;
  rename: (page: Page) => void;
  move: (target: string) => void;
  create: (kind: "page" | "database", parent: string) => void;
  record: () => void;
  history: (target: string) => void;
  find: () => void;
  export: (page: Page) => void;
  trash: (page: Page) => void;
}

function LayoutSwitches({
  book,
  page,
  t,
  mobile,
}: {
  book: Notebook;
  page: Page;
  t: T;
  mobile: boolean;
}) {
  const small = !!book.settings.get("small");

  return (
    <>
      {!mobile && (
        <button
          className="switchitem"
          aria-pressed={page.wide}
          onClick={() => book.change(page.id, { wide: !page.wide })}
        >
          <MoveHorizontal />
          {t("wide")}
          <span className="switch" />
        </button>
      )}
      <button
        className="switchitem"
        aria-pressed={small}
        onClick={() => book.settings.set("small", !small)}
      >
        <ALargeSmall />
        {t("small")}
        <span className="switch" />
      </button>
      <hr />
    </>
  );
}

function AiItems({
  book,
  page,
  t,
  chooseRole,
}: {
  book: Notebook;
  page: Page;
  t: T;
  chooseRole: () => void;
}) {
  const aiOn = useAiOn();
  const role = pageRole(book, page);
  const exclusion = exclusionSource(book.pages, page.id);
  const inherited = !!exclusion && exclusion.id !== page.id;
  const fixed = isFixedAiPage(book, page.id);

  if (!aiOn) return null;

  return (
    <>
      <hr />
      {(page.kind === "page" || page.kind === "row") && !fixed && (
        <button onClick={chooseRole}>
          <Brain />
          <span className="grow">{t("aiUseAs")}</span>
          {role && <small>{t(ROLE_LABELS[role])}</small>}
        </button>
      )}
      <button
        className="switchitem"
        aria-pressed={!!exclusion}
        disabled={inherited}
        onClick={() =>
          void book.change(page.id, { aiExcluded: !page.aiExcluded })
        }
      >
        <EyeOff />
        {t("aiExclude")}
        <span className="switch" />
      </button>
      {inherited && (
        <p className="menunote">
          {t("aiExcludedVia")} „{exclusion?.title || t("untitled")}“
        </p>
      )}
    </>
  );
}

function CreateItems({
  page,
  t,
  create,
}: {
  page: Page;
  t: T;
  create: PageMenuActions["create"];
}) {
  return (
    <>
      <button onClick={() => create("page", page.id)}>
        <FilePlus />
        {t("child")}
      </button>
      <button onClick={() => create("database", page.id)}>
        <Table2 />
        {t("newDb")}
      </button>
    </>
  );
}

function EditItems({
  book,
  page,
  t,
  close,
  showFavorite,
  mobile,
  actions,
}: {
  book: Notebook;
  page: Page;
  t: T;
  close: () => void;
  showFavorite: boolean;
  mobile: boolean;
  actions: PageMenuActions;
}) {
  return (
    <>
      {showFavorite && (
        <button
          onClick={() => {
            void book.change(page.id, { favorite: !page.favorite });
            close();
          }}
        >
          <Star />
          {page.favorite ? t("removeFavorite") : t("addFavorite")}
        </button>
      )}
      {!mobile && (
        <button onClick={() => actions.openTab(page.id)}>
          <AppWindow />
          {t("openInNewTab")}
        </button>
      )}
      <button onClick={() => actions.duplicate(page.id)}>
        <Copy />
        {t("duplicate")}
      </button>
      <button onClick={() => actions.rename(page)}>
        <Pencil />
        {t("rename")}
      </button>
      {page.kind !== "row" && !isFixedAiPage(book, page.id) && (
        <button onClick={() => actions.move(page.id)}>
          <CornerUpRight />
          {t("moveTo")}
        </button>
      )}
    </>
  );
}

function AddItems({
  page,
  t,
  current,
  actions,
}: {
  page: Page;
  t: T;
  current: boolean;
  actions: PageMenuActions;
}) {
  const record = current && page.kind !== "database";

  if (page.kind !== "page" && !record) return null;

  return (
    <>
      <hr />
      {page.kind === "page" && (
        <CreateItems page={page} t={t} create={actions.create} />
      )}
      {record && (
        <button onClick={actions.record}>
          <Mic />
          {t("audioNote")}
        </button>
      )}
    </>
  );
}

function ShareItems({
  page,
  t,
  current,
  mobile,
  actions,
  print,
}: {
  page: Page;
  t: T;
  current: boolean;
  mobile: boolean;
  actions: PageMenuActions;
  print?: () => void;
}) {
  const exportLabel = t(page.kind === "database" ? "csv" : "export");

  return (
    <>
      <hr />
      {current && page.kind !== "database" && (
        <button onClick={actions.find}>
          <Search />
          {t("findInPage")}
        </button>
      )}
      {current && (
        <button onClick={() => actions.history(page.id)}>
          <History />
          {t("history")}
        </button>
      )}
      <button onClick={() => actions.export(page)}>
        {mobile ? <Share /> : <Download />}
        {mobile ? t("shareFile") : exportLabel}
      </button>
      {print && current && page.kind !== "database" && (
        <button onClick={print}>
          <Printer />
          {t("printPage")}
        </button>
      )}
    </>
  );
}

function useWordCount(book: Notebook, page: Page, lang: string) {
  const [words, setWords] = useState<number | null>(null);

  useEffect(() => {
    let current = true;

    void book.load(page.id).then((entry) => {
      const text = String(entry.doc.getMap("meta").get("text") ?? "");

      if (current) setWords(countWords(text, lang));
    });

    return () => {
      current = false;
    };
  }, [book, page.id, lang]);

  return words;
}

function WordCount({
  book,
  page,
  lang,
  t,
}: {
  book: Notebook;
  page: Page;
  lang: string;
  t: T;
}) {
  const words = useWordCount(book, page, lang);

  if (!words) return null;
  const counted = t(words === 1 ? "wordCountOne" : "wordCount");
  const minutes = String(readingMinutes(words));

  return (
    <footer>
      {counted.replace("{n}", words.toLocaleString(lang))} ·{" "}
      {t("readingTime").replace("{n}", minutes)}
    </footer>
  );
}

export function PageMenu({
  book,
  page,
  current,
  anchor,
  t,
  close,
  lang,
  mobile,
  actions,
  print,
}: {
  book: Notebook;
  page: Page;
  current: boolean;
  anchor: DOMRect;
  t: T;
  close: () => void;
  lang: string;
  mobile: boolean;
  actions: PageMenuActions;
  print: () => void;
}) {
  return (
    <Popover anchor={anchor} label={t("actions")} close={close}>
      <div className="menu" onKeyDown={listKeys}>
        {current && (
          <LayoutSwitches book={book} page={page} t={t} mobile={mobile} />
        )}
        <EditItems
          book={book}
          page={page}
          t={t}
          close={close}
          showFavorite={!(mobile && current)}
          mobile={mobile}
          actions={actions}
        />
        <AddItems page={page} t={t} current={current} actions={actions} />
        <AiItems
          book={book}
          page={page}
          t={t}
          chooseRole={actions.chooseRole}
        />
        <ShareItems
          page={page}
          t={t}
          current={current}
          mobile={mobile}
          actions={actions}
          print={mobile ? undefined : print}
        />
        {!isFixedAiPage(book, page.id) && (
          <>
            <hr />
            <button className="danger" onClick={() => actions.trash(page)}>
              <Trash2 />
              {t("toTrash")}
            </button>
          </>
        )}
        <footer>
          {t("editedAt")} {since(book.editedAt(page), lang, t)}
        </footer>
        {current && page.kind !== "database" && (
          <WordCount book={book} page={page} lang={lang} t={t} />
        )}
      </div>
    </Popover>
  );
}
