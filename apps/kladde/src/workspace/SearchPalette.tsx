import {
  ArrowRight,
  CircleX,
  Clock,
  FilePlus,
  HardDrive,
  Keyboard,
  Layers,
  NotebookText,
  Search,
  Settings,
  Sparkles,
  Table2,
  Type,
  X,
  type LucideIcon,
} from "lucide-react";
import { useCallback, useRef, type KeyboardEvent } from "react";
import type { Notebook, Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import type { Reveal } from "../search/reveal";
import { useAiOn } from "../ai/aiSwitch";
import { Panel, listKeys } from "../ui/dialog";
import { LoadingLine } from "../ui/LoadingLine";
import { PageIcon } from "./tree";
import { Highlight } from "../search/Highlight";
import { FileResult } from "../search/FileResult";
import { DriveResult, type DriveEntry } from "../search/DriveResult";
import { DRIVE_TITLE, drivePlace, type DriveItem } from "../drive/drive";
import { recentFiles } from "../drive/DriveRecent";
import { hitKey, searchTerms, type SearchHit } from "../search/search";
import {
  meaningAvailable,
  searchesBy,
  semanticLabel,
  toggledMode,
} from "../search/semantic";
import { wantsNewTab } from "./PageButton";
import { commandHeld } from "./useShortcuts";
import {
  resultKey,
  type Search as SearchState,
  type SearchScope,
} from "./useSearch";
import { useSettledEnter } from "./useSettledEnter";

const RECENT_COUNT = 8;
const QUERY_LENGTH = 256;
const SEARCH_PARTS = [
  {
    part: "words",
    Icon: Type,
    word: "searchWordsShort",
    hint: "searchWordsHint",
  },
  {
    part: "meaning",
    Icon: Sparkles,
    word: "searchMeaning",
    hint: "searchMeaningHint",
  },
] as const;
const SCOPES = [
  { scope: "all", Icon: Layers, word: "all" },
  { scope: "workspace", Icon: NotebookText, word: "workspace" },
  { scope: "drive", Icon: HardDrive, word: "drive" },
] as const;
const SCOPE_STEPS: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1 };

interface Found {
  page: Page;
  files: SearchHit[];
  snippet: string;
  matched: string;
  similar: boolean;
}

type OpenFound = (
  target: string,
  found: Omit<Reveal, "page">,
  inNewTab?: boolean,
) => void;

export interface PaletteActions {
  openFound: OpenFound;
  openInDrive: (item: DriveItem) => void;
  askAi: (text: string) => void;
  createPage: () => void;
  createDatabase: () => void;
  settings: () => void;
  shortcuts: () => void;
  close: () => void;
}

function groupHits(book: Notebook, hits: SearchHit[], similar: Set<string>) {
  const byPage = new Map<string, Found>();

  for (const hit of hits) {
    const page = book.pages.get(hit.doc);

    if (!page || page.archived || page.kind === "chat") continue;
    const result = byPage.get(page.id) ?? {
      page,
      files: [],
      snippet: "",
      matched: "",
      similar: true,
    };

    byPage.set(page.id, result);
    result.similar &&= similar.has(hitKey(hit));

    if (hit.file) {
      result.files.push(hit);
      continue;
    }

    result.snippet = hit.snippet;
    result.matched = hit.matched ?? "";
  }

  return Array.from(byPage.values());
}

function recentFound(book: Notebook, all: Page[]): Found[] {
  return all
    .filter((p) => !p.archived && p.kind !== "chat")
    .sort((a, b) => book.editedAt(b) - book.editedAt(a))
    .slice(0, RECENT_COUNT)
    .map((page) => ({
      page,
      files: [],
      snippet: "",
      matched: "",
      similar: false,
    }));
}

function recentInDrive(drive: Notebook): DriveEntry[] {
  return recentFiles(drive)
    .slice(0, RECENT_COUNT)
    .map(({ item }) => ({
      item,
      place: drivePlace(drive, item.parent, DRIVE_TITLE),
    }));
}

function driveEntries(search: SearchState, searching: boolean): DriveEntry[] {
  if (search.scope === "workspace") return [];
  if (searching) return search.drive.hits;
  if (search.scope !== "drive" || !search.driveBook) return [];

  return recentInDrive(search.driveBook);
}

function pageEntries(
  book: Notebook,
  all: Page[],
  search: SearchState,
  searching: boolean,
) {
  if (search.scope === "drive") return [];
  if (searching) return groupHits(book, search.hits, search.similar);

  return recentFound(book, all);
}

function placeholderOf(scope: SearchScope, mobile: boolean) {
  if (scope === "drive") return "driveSearchPlaceholder";

  return mobile ? "search" : "searchContents";
}

function SearchResult({
  book,
  found,
  query,
  marked,
  t,
  openFound,
}: {
  book: Notebook;
  found: Found;
  query: string;
  marked: boolean;
  t: T;
  openFound: OpenFound;
}) {
  const { page, files, snippet } = found;
  const terms = searchTerms(query);
  const pageTerms = found.similar && found.matched ? [found.matched] : terms;
  const lowerQuery = query.trim().toLowerCase();
  const parent = page.parent ? book.pages.get(page.parent) : undefined;

  return (
    <div className="search-result">
      <button
        onClick={(e) =>
          openFound(page.id, { terms: pageTerms }, wantsNewTab(e))
        }
      >
        <PageIcon page={page} />
        <span className="grow searchhit">
          <span>
            <Highlight text={page.title || t("untitled")} query={lowerQuery} />
            {marked && found.similar && (
              <em
                className="similartag"
                role="img"
                title={t("similarMatch")}
                aria-label={t("similarMatch")}
              >
                <Sparkles aria-hidden="true" />
              </em>
            )}
          </span>
          {!files.length && snippet && (
            <small>
              <Highlight text={snippet} query={lowerQuery} />
            </small>
          )}
        </span>
        {parent && <small>{parent.title}</small>}
      </button>
      {files.map((hit) => (
        <FileResult
          key={hit.file}
          space={book.id}
          hit={hit}
          query={lowerQuery}
          t={t}
          open={() =>
            openFound(hit.doc, {
              terms,
              file: hit.file ?? undefined,
              index: hit.page,
              found: hit.matched || terms[0],
            })
          }
        />
      ))}
    </div>
  );
}

function GroupTitle({ Icon, title }: { Icon: LucideIcon; title: string }) {
  return (
    <h4 className="resultgroup">
      <Icon aria-hidden="true" />
      {title}
    </h4>
  );
}

function SearchStatus({
  search,
  empty,
  t,
}: {
  search: SearchState;
  empty: boolean;
  t: T;
}) {
  const { query, hitsFor, indexPending, error, mode, semantic } = search;
  const building = mode !== "words" && !!semantic && semantic.phase !== "ready";

  if (!query.trim()) return null;

  return (
    <>
      {building && (
        <p className="muted" role="status">
          {t("semanticIndex")}: {semanticLabel(semantic, t)}
        </p>
      )}
      {indexPending > 0 && (
        <p className="muted" role="status">
          {t("indexPending")} · {indexPending}
        </p>
      )}
      {error && <p role="alert">{error}</p>}
      {hitsFor === resultKey(query, mode) &&
        !error &&
        !indexPending &&
        empty && <p className="muted">{t("noResults")}</p>}
    </>
  );
}

function quickActionsFor(actions: PaletteActions, mobile: boolean) {
  const all = [
    ["newPage", FilePlus, actions.createPage, "n"],
    ["newDb", Table2, actions.createDatabase, ""],
    ["settings", Settings, actions.settings, ","],
    ["shortcuts", Keyboard, actions.shortcuts, "?"],
  ] as const;

  return all.filter(([word]) => !mobile || word !== "shortcuts");
}

function quickActionKey(
  e: KeyboardEvent<HTMLDivElement>,
  actions: PaletteActions,
  mobile: boolean,
) {
  if (!commandHeld(e.nativeEvent) || e.nativeEvent.isComposing) return false;
  const pressed = e.key.toLowerCase();
  const chosen = quickActionsFor(actions, mobile).find(
    ([, , , key]) => key !== "" && key === pressed,
  );

  if (!chosen) return false;
  e.preventDefault();
  chosen[2]();

  return true;
}

function hideKeyboardOnEnter(
  e: KeyboardEvent<HTMLDivElement>,
  mobile: boolean,
) {
  if (!mobile || e.key !== "Enter" || e.nativeEvent.isComposing) return false;
  if (!(e.target instanceof HTMLInputElement)) return false;
  e.preventDefault();
  e.target.blur();

  return true;
}

function SearchActions({
  query,
  t,
  mobile,
  actions,
}: {
  query: string;
  t: T;
  mobile: boolean;
  actions: PaletteActions;
}) {
  const lowerQuery = query.trim().toLowerCase();
  const askable = useAiOn() && !!lowerQuery;
  const quickActions = quickActionsFor(actions, mobile).filter(([word]) =>
    t(word).toLowerCase().includes(lowerQuery),
  );

  return (
    <>
      {(quickActions.length > 0 || askable) && <h4>{t("actions")}</h4>}
      {askable && (
        <button onClick={() => actions.askAi(query.trim())}>
          <Sparkles />
          <span className="grow">
            {t("askAiShort")}: „{query.trim()}“
          </span>
        </button>
      )}
      {quickActions.map(([word, Icon, action, keys]) => (
        <button
          key={word}
          aria-keyshortcuts={keys ? "Meta+" + keys : undefined}
          onClick={action}
        >
          <Icon />
          <span className="grow">{t(word)}</span>
          {!mobile && keys && (
            <kbd aria-hidden="true">⌘{keys.toUpperCase()}</kbd>
          )}
        </button>
      ))}
    </>
  );
}

function SearchModes({ search, t }: { search: SearchState; t: T }) {
  if (!meaningAvailable(search.semantic)) return null;

  return (
    <div className="searchmodes" role="group" aria-label={t("searchMode")}>
      {SEARCH_PARTS.map(({ part, Icon, word, hint }) => (
        <button
          key={part}
          role="switch"
          aria-checked={searchesBy(search.mode, part)}
          aria-disabled={search.mode === part || undefined}
          title={t(hint)}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => search.setMode(toggledMode(search.mode, part))}
        >
          <Icon />
          {t(word)}
        </button>
      ))}
    </div>
  );
}

function SearchScopes({ search, t }: { search: SearchState; t: T }) {
  if (!search.driveOffered) return null;

  const step = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = SCOPE_STEPS[e.key];

    if (!by) return;
    e.preventDefault();
    const at = SCOPES.findIndex(({ scope }) => scope === search.scope);
    const next = SCOPES[(at + by + SCOPES.length) % SCOPES.length];

    search.setScope(next.scope);
    e.currentTarget.querySelectorAll("button")[SCOPES.indexOf(next)]?.focus();
  };

  return (
    <div
      className="segmented searchscopes"
      role="radiogroup"
      aria-label={t("searchScope")}
      onKeyDown={step}
    >
      {SCOPES.map(({ scope, Icon, word }) => (
        <button
          key={scope}
          role="radio"
          aria-checked={search.scope === scope}
          tabIndex={search.scope === scope ? 0 : -1}
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => search.setScope(scope)}
        >
          <Icon aria-hidden="true" />
          {t(word)}
        </button>
      ))}
    </div>
  );
}

function DriveGroup({
  search,
  entries,
  searching,
  t,
  open,
}: {
  search: SearchState;
  entries: DriveEntry[];
  searching: boolean;
  t: T;
  open: (item: DriveItem) => void;
}) {
  const query = search.query.trim().toLowerCase();
  const more = search.scope === "all" && search.drive.more;

  if (!entries.length) return null;

  return (
    <>
      <GroupTitle
        Icon={searching ? HardDrive : Clock}
        title={searching ? t("drive") : t("recent")}
      />
      {entries.map((entry) => (
        <DriveResult
          key={entry.item.id}
          space={search.driveBook?.id ?? ""}
          found={entry}
          query={query}
          t={t}
          open={() => open(entry.item)}
        />
      ))}
      {more && (
        <button className="showmore" onClick={() => search.setScope("drive")}>
          <ArrowRight />
          <span className="grow">{t("driveAllResults")}</span>
        </button>
      )}
    </>
  );
}

function PaletteHints({ t }: { t: T }) {
  return (
    <footer className="palettehints" aria-hidden="true">
      <span>
        <kbd>↑</kbd>
        <kbd>↓</kbd>
        {t("hintSelect")}
      </span>
      <span>
        <kbd>↵</kbd>
        {t("hintOpen")}
      </span>
      <span>
        <kbd>⌘↵</kbd>
        {t("openInNewTab")}
      </span>
      <span>
        <kbd>esc</kbd>
        {t("close")}
      </span>
      <span>
        <kbd>⌘?</kbd>
        {t("shortcuts")}
      </span>
    </footer>
  );
}

export function SearchPalette({
  book,
  all,
  search,
  t,
  mobile,
  actions,
}: {
  book: Notebook;
  all: Page[];
  search: SearchState;
  t: T;
  mobile: boolean;
  actions: PaletteActions;
}) {
  const { query, setQuery, scrolled } = search;
  const resumed = !!search.returnTo;
  const body = useRef<HTMLDivElement>(null);
  const restoreScroll = useCallback(
    (node: HTMLDivElement | null) => {
      body.current = node;
      if (node && resumed) node.scrollTop = scrolled.current;
    },
    [resumed, scrolled],
  );
  const searching = !!query.trim();
  const found = pageEntries(book, all, search, searching);
  const inDrive = driveEntries(search, searching);
  const settled =
    !searching ||
    !!search.error ||
    search.hitsFor === resultKey(query, search.mode);
  const holdEnter = useSettledEnter(query, settled);

  return (
    <Panel
      bare
      title={t("search")}
      t={t}
      close={actions.close}
      focus={resumed ? body : undefined}
      className="palette searchpalette"
    >
      <div
        ref={restoreScroll}
        className="palettebody"
        tabIndex={resumed ? -1 : undefined}
        onKeyDown={(e) =>
          quickActionKey(e, actions, mobile) ||
          hideKeyboardOnEnter(e, mobile) ||
          holdEnter(e) ||
          listKeys(e)
        }
        onScroll={(e) => (scrolled.current = e.currentTarget.scrollTop)}
      >
        <div className="searchrow">
          <label className="searchbox">
            <Search />
            <input
              autoFocus={!resumed}
              aria-label={t("search")}
              placeholder={t(placeholderOf(search.scope, mobile))}
              enterKeyHint="search"
              maxLength={QUERY_LENGTH}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
            />
            {mobile && searching && (
              <button
                className="searchclear"
                tabIndex={-1}
                aria-label={t("clearSearch")}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => setQuery("")}
              >
                <CircleX />
              </button>
            )}
          </label>
          <SearchModes search={search} t={t} />
          {mobile && (
            <button
              className="searchclose"
              tabIndex={-1}
              aria-label={t("close")}
              onClick={actions.close}
            >
              <X />
            </button>
          )}
        </div>
        <SearchScopes search={search} t={t} />
        <div className="results">
          {found.length > 0 && (
            <GroupTitle
              Icon={searching ? NotebookText : Clock}
              title={searching ? t("pages") : t("recent")}
            />
          )}
          {found.map((item) => (
            <SearchResult
              key={item.page.id}
              book={book}
              found={item}
              query={query}
              marked={search.mode === "both"}
              t={t}
              openFound={actions.openFound}
            />
          ))}
          <DriveGroup
            search={search}
            entries={inDrive}
            searching={searching}
            t={t}
            open={actions.openInDrive}
          />
          {search.scope === "drive" && !search.driveBook && (
            <LoadingLine t={t} />
          )}
          <SearchStatus
            search={search}
            empty={found.length === 0 && inDrive.length === 0}
            t={t}
          />
          {search.scope !== "drive" && (
            <SearchActions
              query={query}
              t={t}
              mobile={mobile}
              actions={actions}
            />
          )}
        </div>
        {!mobile && <PaletteHints t={t} />}
      </div>
    </Panel>
  );
}
