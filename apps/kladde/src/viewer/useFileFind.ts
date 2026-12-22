import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import { command } from "../platform/native";
import { findableQuery } from "../search/FindBar";
import type { FoundBox, FoundView, PageMarks } from "./foundMarks";
import type { PdfSource } from "./pdfPages";
import {
  ALL_PAGES,
  MAX_MATCHES,
  NOTHING_GATHERED,
  currentMatch,
  gathered,
  pageMarks,
  searchRange,
  type FileMatch,
  type Gathered,
} from "./fileFind";

interface Found extends Gathered {
  key: string;
  searching: boolean;
}

const SEARCH_DELAY_MS = 250;
const NO_MATCHES: FileMatch[] = [];
const NO_MARKS = new Map<number, PageMarks>();

function unsearched(key: string): Found {
  return { ...NOTHING_GATHERED, key, searching: true };
}

function of(known: Found | undefined, key: string): Found {
  return known?.key === key ? known : unsearched(key);
}

async function searchFile(
  source: PdfSource & { term: string },
  start: number,
  keep: (matches: FileMatch[], earlier: boolean) => boolean,
) {
  const ask = (first: number, end: number) =>
    command<unknown>("find_all_in_attachment", {
      ...source,
      pages: { first, end },
    });
  const fromStart = await searchRange(ask, start, ALL_PAGES, (matches) =>
    keep(matches, false),
  );

  if (fromStart)
    await searchRange(ask, 0, start, (matches) => keep(matches, true));
}

function useFound(
  { space, doc, file }: PdfSource,
  term: string,
  key: string,
  startPage: RefObject<number>,
) {
  const [found, setFound] = useState<Found>();

  useEffect(() => {
    if (!term) return;
    let live = true;
    let kept = 0;
    const keep = (matches: FileMatch[], earlier: boolean) => {
      if (!live) return false;
      kept += matches.length;
      setFound((known) => gathered(of(known, key), matches, earlier));

      return kept < MAX_MATCHES;
    };
    const settle = () => {
      if (live) setFound((known) => ({ ...of(known, key), searching: false }));
    };
    const search = () => {
      setFound((known) => (known?.key === key ? unsearched(key) : known));

      return searchFile({ space, doc, file, term }, startPage.current, keep);
    };
    const timer = setTimeout(
      () => void search().then(settle, settle),
      SEARCH_DELAY_MS,
    );

    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [key, space, doc, file, term, startPage]);

  return [found, setFound] as const;
}

function useFileMatches(
  source: PdfSource,
  query: string,
  startPage: RefObject<number>,
) {
  const term = query.trim();
  const key = [source.space, source.doc, source.file, term].join("\n");
  const [found, setFound] = useFound(source, term, key, startPage);
  const choose = useCallback(
    (chosen: number) => setFound((known) => known && { ...known, chosen }),
    [setFound],
  );
  const before = found?.before ?? NO_MATCHES;
  const after = found?.after ?? NO_MATCHES;
  const matches = useMemo(() => [...before, ...after], [before, after]);
  const settled = found?.key === key;

  if (!term || !found)
    return {
      matches: NO_MATCHES,
      current: 0,
      searching: !!term,
      settled: false,
      choose,
    };

  return {
    matches,
    current: currentMatch(found),
    searching: !settled || (found.searching && !matches.length),
    settled,
    choose,
  };
}

export function useFileFind(source: PdfSource, initial: string, page: number) {
  const [open, setOpen] = useState(false);
  const [touched, setTouched] = useState(false);
  const [query, setQuery] = useState("");
  const [requested, setRequested] = useState(0);
  const [stepped, setStepped] = useState(0);
  const startPage = useRef(page);
  const { matches, current, searching, settled, choose } = useFileMatches(
    source,
    open ? query : "",
    startPage,
  );
  const marks = useMemo(
    () => (open ? pageMarks(matches, current) : NO_MARKS),
    [open, matches, current],
  );

  useEffect(() => {
    startPage.current = page;
  }, [page]);

  function show() {
    setOpen(true);
    setTouched(true);
    setQuery((known) => known || findableQuery(initial));
    setRequested((count) => count + 1);
  }

  function step(by: number) {
    if (!matches.length) return;
    choose((current + by + matches.length) % matches.length);
    setStepped((count) => count + 1);
  }

  return {
    open,
    touched,
    query,
    setQuery,
    requested,
    total: matches.length,
    current,
    match: matches.at(current),
    searching,
    settled,
    stepped,
    marks,
    show,
    hide: () => setOpen(false),
    step,
  };
}

export type FileFind = ReturnType<typeof useFileFind>;

export function useRevealedMatch(
  find: FileFind,
  reveal: (page: number, box?: FoundBox) => void,
) {
  const { match, stepped } = find;

  useEffect(() => {
    if (match) reveal(match.page, match.boxes[0]);
  }, [match, stepped, reveal]);
}

export function shownMarks(
  find: FileFind,
  page: number,
  revealed: PageMarks | undefined,
): FoundView | undefined {
  if (find.open && find.query.trim()) {
    const marks = find.marks.get(page);

    return marks && { marks, centered: marks.current.length > 0 };
  }

  if (find.touched || !revealed) return undefined;

  return { marks: revealed, centered: true };
}
