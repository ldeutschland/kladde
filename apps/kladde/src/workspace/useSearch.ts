import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DRIVE_TITLE } from "../drive/drive";
import {
  NO_FILTERS,
  fusedFound,
  meaningFound,
  searchDrive,
  type DriveFound,
} from "../drive/searching";
import { existingDrive } from "../drive/useDrive";
import type { Notebook } from "../notebook/notebook";
import type { Reveal } from "../search/reveal";
import {
  fusedHits,
  hitKey,
  searchContent,
  semanticContent,
  type SearchHit,
} from "../search/search";
import {
  defaultSearchMode,
  meaningAvailable,
  searchMode,
  useSemanticStatus,
  type SearchMode,
} from "../search/semantic";

const SEARCH_DELAY_MS = 80;
const MEANING_DELAY_MS = 250;
const PENDING_RETRY_MS = 1200;
const DRIVE_GROUP = 5;

interface Found {
  hits: SearchHit[];
  pending: number;
  query: string;
}

interface SearchReturn {
  page: string;
  from: string;
}

interface DriveHits {
  hits: DriveFound[];
  space: string;
  query: string;
}

const NOTHING_FOUND: Found = { hits: [], pending: 0, query: "" };
const NO_DRIVE: DriveHits = { hits: [], space: "", query: "" };

export function resultKey(query: string, mode: SearchMode) {
  return mode + "\n" + query.trim();
}

function similarOnly(exact: SearchHit[], similar: SearchHit[]) {
  const found = new Set(exact.map(hitKey));

  return new Set(similar.map(hitKey).filter((key) => !found.has(key)));
}

function useSearchMode(book: Notebook, active: boolean) {
  const semantic = useSemanticStatus(book.id, active).status;
  const [chosen, setMode] = useState<SearchMode | null>(null);
  const mode = searchMode(semantic, chosen, defaultSearchMode(book));

  return { semantic, mode, setMode };
}

function useWordHits(book: Notebook, query: string, enabled: boolean) {
  const [found, setFound] = useState(NOTHING_FOUND);
  const [error, setError] = useState("");

  useEffect(() => {
    const wanted = query.trim();

    if (!enabled || !wanted) return;
    let current = true;

    setError("");

    async function refresh() {
      try {
        await book.flush();
        const result = await searchContent(book.id, wanted);

        if (!current) return;
        setFound({ ...result, query: wanted });
        if (result.pending) timer = setTimeout(refresh, PENDING_RETRY_MS);
      } catch (problem) {
        if (current) setError(String(problem));
      }
    }

    let timer = setTimeout(refresh, SEARCH_DELAY_MS);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [enabled, query, book]);

  if (!enabled) return { ...NOTHING_FOUND, query: query.trim(), error: "" };

  return { ...found, error };
}

function useMeaningHits(book: Notebook, query: string, enabled: boolean) {
  const [found, setFound] = useState(NOTHING_FOUND);

  useEffect(() => {
    const wanted = query.trim();

    if (!enabled || !wanted) return;
    let current = true;
    const timer = setTimeout(async () => {
      const hits = await semanticContent(book.id, wanted);

      if (current) setFound({ hits, pending: 0, query: wanted });
    }, MEANING_DELAY_MS);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [enabled, query, book]);

  return enabled ? found : { ...NOTHING_FOUND, query: query.trim() };
}

async function driveFound(wanted: string, meaning: boolean) {
  const drive = await existingDrive().catch(() => null);

  if (!drive) return { hits: [], space: "" };
  const words = searchDrive(
    drive,
    wanted,
    NO_FILTERS,
    null,
    0,
    DRIVE_TITLE,
  ).then(
    (found) => found.found,
    () => [],
  );
  const similar = meaning
    ? semanticContent(drive.id, wanted).then((hits) =>
        meaningFound(drive, hits, DRIVE_TITLE),
      )
    : Promise.resolve([]);
  const fused = fusedFound(await Promise.all([words, similar]));

  return { hits: fused.slice(0, DRIVE_GROUP), space: drive.id };
}

function useDriveHits(query: string, enabled: boolean, meaning: boolean) {
  const [found, setFound] = useState(NO_DRIVE);
  const wanted = query.trim();

  useEffect(() => {
    if (!enabled || !wanted) return;
    let current = true;
    const timer = setTimeout(async () => {
      const result = await driveFound(wanted, meaning);

      if (current) setFound({ ...result, query: wanted });
    }, SEARCH_DELAY_MS);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [enabled, wanted, meaning]);

  return enabled && found.query === wanted ? found : NO_DRIVE;
}

export function useSearch(book: Notebook, active: boolean) {
  const [query, setQuery] = useState(""),
    [reveal, setReveal] = useState<Reveal | null>(null),
    [returnTo, setReturnTo] = useState<SearchReturn | null>(null);
  const scrolled = useRef(0);
  const revealed = useCallback(() => setReveal(null), []);
  const { semantic, mode, setMode } = useSearchMode(book, active);
  const restart = useCallback(() => {
    setQuery("");
    setMode(null);
    setReturnTo(null);
    scrolled.current = 0;
  }, [setMode]);
  const words = useWordHits(book, query, active && mode !== "meaning");
  const meaning = useMeaningHits(book, query, active && mode !== "words");
  const drive = useDriveHits(
    query,
    active,
    mode !== "words" || !meaningAvailable(semantic),
  );
  const hits = useMemo(
    () => fusedHits([words.hits, meaning.hits]),
    [words.hits, meaning.hits],
  );
  const similar = useMemo(
    () => similarOnly(words.hits, meaning.hits),
    [words.hits, meaning.hits],
  );
  const complete =
    words.query === query.trim() && meaning.query === query.trim();

  return {
    query,
    setQuery,
    hits,
    similar,
    drive,
    hitsFor: complete ? resultKey(query, mode) : "",
    mode,
    setMode,
    semantic,
    indexPending: words.pending,
    error: words.error,
    reveal,
    setReveal,
    revealed,
    returnTo,
    setReturnTo,
    scrolled,
    restart,
  };
}

export type Search = ReturnType<typeof useSearch>;
