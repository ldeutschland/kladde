import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import {
  Ellipsis,
  FolderOpen,
  Search,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { Highlight } from "../search/Highlight";
import type { T, Word } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import type { DriveItem } from "./drive";
import { formatDate } from "./driveFormat";
import {
  DATE_RANGES,
  FAMILIES,
  NO_FILTERS,
  PAGE_SIZE,
  SIZE_RANGES,
  foundIn,
  isFiltering,
  searchDrive,
  type DriveFilters,
  type DriveFound,
  type DriveResults,
} from "./searching";
import { DriveThumb } from "./DriveThumb";
import type { DriveActions } from "./driveActions";
import { itemMenu, showMenuBelow } from "./driveMenus";
import { KIND_GROUPS } from "./driveKinds";
import { showContextMenu } from "../ui/ContextMenu";
import { driveStep } from "./driveSteps";

const SEARCH_DELAY_MS = 150;
const SHOWN_FAMILIES = FAMILIES.filter(
  (family) => family !== "text" && family !== "archive",
);
const DATE_WORDS: Record<(typeof DATE_RANGES)[number], Word> = {
  today: "driveToday",
  week: "driveLastWeek",
  month: "driveLastMonth",
  year: "driveThisYear",
};
const SIZE_WORDS: Record<(typeof SIZE_RANGES)[number], Word> = {
  small: "driveSmall",
  medium: "driveMedium",
  large: "driveLarge",
};

export interface DriveSearchState {
  query: string;
  setQuery: (query: string) => void;
  filters: DriveFilters;
  setFilters: (filters: DriveFilters) => void;
  active: boolean;
  filtering: boolean;
  setFiltering: (filtering: boolean) => void;
  results: DriveResults | null;
  failed: boolean;
  loadMore: () => void;
  reset: () => void;
  field: RefObject<HTMLInputElement | null>;
}

const EMPTY: DriveResults = { found: [], pending: 0, more: false };

interface Shown {
  key: string;
  pages: DriveResults[];
  failed: boolean;
}

function withPage(
  earlier: Shown | null,
  key: string,
  offset: number,
  page: DriveResults,
): Shown {
  const kept = earlier?.key === key ? earlier.pages : [];

  return {
    key,
    pages: [...kept.slice(0, offset / PAGE_SIZE), page],
    failed: false,
  };
}

function merged(
  drive: Notebook,
  pages: DriveResults[],
  root: string,
): DriveResults | null {
  const last = pages.at(-1);

  if (!last) return null;
  const hits = pages.flatMap((page) => page.found.map((found) => found.hit));

  return { ...last, found: foundIn(drive, hits, root) };
}

function useResults(
  drive: Notebook,
  query: string,
  filters: DriveFilters,
  folder: string | null,
  root: string,
) {
  const wanted = query.trim();
  const active = wanted !== "" || (filters.everywhere && isFiltering(filters));
  const key = JSON.stringify([wanted, filters, folder]);
  const [paging, setPaging] = useState({ key, offset: 0 });
  const [shown, setShown] = useState<Shown | null>(null);
  const offset = paging.key === key ? paging.offset : 0;

  if (paging.key !== key) setPaging({ key, offset: 0 });

  useEffect(() => {
    if (!active) return;
    let current = true;
    const timer = setTimeout(() => {
      searchDrive(drive, wanted, filters, folder, offset, root).then(
        (page) =>
          current &&
          setShown((earlier) => withPage(earlier, key, offset, page)),
        () => current && setShown({ key, pages: [], failed: true }),
      );
    }, SEARCH_DELAY_MS);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [drive, wanted, filters, folder, offset, root, active, key]);

  const mine = active && shown?.key === key ? shown : null;
  const loaded = mine?.pages.length ?? 0;

  return {
    active,
    results: mine ? merged(drive, mine.pages, root) : null,
    failed: mine?.failed ?? false,
    loadMore: () => setPaging({ key, offset: loaded * PAGE_SIZE }),
  };
}

export function useDriveSearch(
  drive: Notebook,
  folder: string | null,
  root: string,
): DriveSearchState {
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState(NO_FILTERS);
  const [filtering, setFiltering] = useState(false);
  const [scope, setScope] = useState(folder);
  const field = useRef<HTMLInputElement>(null);

  if (scope !== folder) {
    setScope(folder);
    setQuery("");
    setFilters(NO_FILTERS);
    setFiltering(false);
  }

  const found = useResults(drive, query, filters, folder, root);

  return {
    query,
    setQuery,
    filters,
    setFilters,
    ...found,
    filtering: filtering || found.active,
    setFiltering,
    reset: () => {
      setQuery("");
      setFilters(NO_FILTERS);
      setFiltering(false);
    },
    field,
  };
}

export function DriveSearchField({
  search,
  t,
}: {
  search: DriveSearchState;
  t: T;
}) {
  const clear = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || !search.active) return;
    e.preventDefault();
    e.stopPropagation();
    search.reset();
  };

  return (
    <div className="drivesearch">
      <label>
        <Search aria-hidden="true" />
        <input
          ref={search.field}
          type="search"
          value={search.query}
          placeholder={t("driveSearchPlaceholder")}
          aria-label={t("driveSearchPlaceholder")}
          onChange={(e) => search.setQuery(e.target.value)}
          onKeyDown={clear}
        />
      </label>
      <button
        aria-label={t("filter")}
        title={t("filter")}
        aria-pressed={search.filtering}
        onClick={() =>
          search.filtering ? search.reset() : search.setFiltering(true)
        }
      >
        <SlidersHorizontal />
      </button>
    </div>
  );
}

function Chip({
  pressed,
  label,
  toggle,
}: {
  pressed: boolean;
  label: string;
  toggle: () => void;
}) {
  return (
    <button className="drivechip" aria-pressed={pressed} onClick={toggle}>
      {label}
    </button>
  );
}

function toggled<V>(list: V[], value: V) {
  return list.includes(value)
    ? list.filter((kept) => kept !== value)
    : [...list, value];
}

function FilterGroup({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="drivechips" role="group" aria-label={label}>
      <span className="drivechiplabel">{label}</span>
      {children}
    </div>
  );
}

export function DriveFilterBar({
  search,
  folder,
  t,
}: {
  search: DriveSearchState;
  folder: string | null;
  t: T;
}) {
  const { filters, setFilters } = search;
  const change = (next: Partial<DriveFilters>) =>
    setFilters({ ...filters, ...next });

  return (
    <div className="drivefilters">
      <FilterGroup label={t("driveKind")}>
        {SHOWN_FAMILIES.map((family) => (
          <Chip
            key={family}
            label={t(KIND_GROUPS[family])}
            pressed={filters.families.includes(family)}
            toggle={() =>
              change({ families: toggled(filters.families, family) })
            }
          />
        ))}
      </FilterGroup>
      <FilterGroup label={t("driveModified")}>
        {DATE_RANGES.map((date) => (
          <Chip
            key={date}
            label={t(DATE_WORDS[date])}
            pressed={filters.date === date}
            toggle={() => change({ date: filters.date === date ? null : date })}
          />
        ))}
      </FilterGroup>
      <FilterGroup label={t("driveSize")}>
        {SIZE_RANGES.map((size) => (
          <Chip
            key={size}
            label={t(SIZE_WORDS[size])}
            pressed={filters.size === size}
            toggle={() => change({ size: filters.size === size ? null : size })}
          />
        ))}
      </FilterGroup>
      <FilterGroup label={t("driveLocation")}>
        <Chip
          label={t(folder ? "driveThisFolder" : "driveTopLevel")}
          pressed={!filters.everywhere}
          toggle={() => change({ everywhere: false })}
        />
        <Chip
          label={t("driveEverywhere")}
          pressed={filters.everywhere}
          toggle={() => change({ everywhere: true })}
        />
      </FilterGroup>
    </div>
  );
}

function shownMatch(found: DriveFound, query: string, t: T) {
  const { hit } = found;

  if (hit.snippet) return <Highlight text={hit.snippet} query={query} />;
  if (hit.label && hit.matched)
    return t("driveRecognized").replace("{label}", hit.matched);

  return null;
}

function ResultRow({
  found,
  space,
  query,
  openItem,
  showFolder,
  actions,
  t,
  lang,
}: {
  found: DriveFound;
  space: string;
  query: string;
  openItem: (item: DriveItem) => void;
  showFolder: (item: DriveItem) => void;
  actions: DriveActions;
  t: T;
  lang: string;
}) {
  const { item } = found;
  const match = shownMatch(found, query, t);

  return (
    <div
      className="driverow drivefoundrow"
      role="listitem"
      onContextMenu={(e) => showContextMenu(e, itemMenu(item, actions, t))}
    >
      <button className="drivename" onClick={() => openItem(item)}>
        <DriveThumb space={space} item={item} className="drivefoundthumb" />
        <span className="drivefoundtext">
          <span>{item.name}</span>
          {match && <span className="drivesnippet">{match}</span>}
        </span>
      </button>
      <span className="drivemeta" data-column="place" title={found.place}>
        {found.place}
      </span>
      <span className="drivemeta" data-column="modified">
        {formatDate(item.modified, lang)}
      </span>
      <span className="driverowactions">
        <button
          aria-label={t("driveShowInFolder") + ": " + item.name}
          title={t("driveShowInFolder")}
          onClick={() => showFolder(item)}
        >
          <FolderOpen />
        </button>
        <button
          aria-label={t("driveItemActions").replace("{name}", item.name)}
          title={t("driveItemActions").replace("{name}", item.name)}
          onClick={(e) =>
            showMenuBelow(e.currentTarget, itemMenu(item, actions, t))
          }
        >
          <Ellipsis />
        </button>
      </span>
    </div>
  );
}

export function DriveSearchResults({
  search,
  drive,
  openItem,
  open,
  actions,
  t,
  lang,
}: {
  search: DriveSearchState;
  drive: Notebook;
  openItem: (item: DriveItem) => void;
  open: (step: string) => void;
  actions: DriveActions;
  t: T;
  lang: string;
}) {
  const results = search.results ?? EMPTY;

  if (search.failed)
    return (
      <p className="driveproblem" role="alert">
        {t("driveSearchFailed")}
      </p>
    );

  return (
    <section className="drivefound" aria-label={t("driveSearchResults")}>
      <span className="hidden" role="status">
        {search.results &&
          t("driveHitCount").replace("{count}", String(results.found.length))}
      </span>
      {results.pending > 0 && (
        <p className="drivenote" role="status">
          {t("driveSearchPending")}
        </p>
      )}
      {results.found.length ? (
        <div
          className="drivelist"
          role="list"
          aria-label={t("driveSearchResults")}
        >
          {results.found.map((found) => (
            <ResultRow
              key={found.item.id}
              found={found}
              space={drive.id}
              query={search.query}
              openItem={openItem}
              showFolder={(item) => open(driveStep(item.parent))}
              actions={actions}
              t={t}
              lang={lang}
            />
          ))}
        </div>
      ) : (
        search.results && (
          <div className="driveempty">
            <X />
            <p>{t("driveNoHits")}</p>
            <button onClick={search.reset}>{t("driveResetFilters")}</button>
          </div>
        )
      )}
      {results.more && (
        <button className="drivemore" onClick={search.loadMore}>
          {t("driveLoadMore")}
        </button>
      )}
    </section>
  );
}
