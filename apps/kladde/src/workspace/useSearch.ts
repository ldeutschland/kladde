import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { DRIVE_TITLE, localDriveId } from "../drive/drive";
import {
  NO_FILTERS,
  PAGE_SIZE,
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
const DRIVE_RETRY_MS = 2000;

export type SearchScope = "all" | "workspace" | "drive";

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
  more: boolean;
  key: string;
}

const NOTHING_FOUND: Found = { hits: [], pending: 0, query: "" };
const NO_DRIVE: DriveHits = { hits: [], more: false, key: "" };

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

async function driveFound(
  drive: Notebook,
  wanted: string,
  meaning: boolean,
  limit: number,
) {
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

  return { hits: fused.slice(0, limit), more: fused.length > limit };
}

function useSearchDrive(active: boolean) {
  const [drive, setDrive] = useState<Notebook | null | undefined>(undefined);
  const [offered, setOffered] = useState(false);
  const [failures, setFailures] = useState(0);

  useEffect(() => {
    if (!active) return;
    let current = true;
    let retry: ReturnType<typeof setTimeout> | undefined;
    const open = async () => {
      const id = await localDriveId();

      if (current) setOffered(id !== null);
      const found = await existingDrive();

      if (current) setDrive(found);
    };

    open().catch(() => {
      if (!current) return;
      setDrive((known) => known ?? null);
      retry = setTimeout(() => setFailures((n) => n + 1), DRIVE_RETRY_MS);
    });

    return () => {
      current = false;
      clearTimeout(retry);
    };
  }, [active, failures]);

  return { drive, offered };
}

function useDriveHits(
  drive: Notebook | null | undefined,
  query: string,
  enabled: boolean,
  meaning: boolean,
  limit: number,
) {
  const [found, setFound] = useState(NO_DRIVE);
  const wanted = query.trim();
  const key = limit + "\n" + wanted;

  useEffect(() => {
    if (!enabled || !wanted || !drive) return;
    let current = true;
    const timer = setTimeout(async () => {
      const result = await driveFound(drive, wanted, meaning, limit);

      if (current) setFound({ ...result, key });
    }, SEARCH_DELAY_MS);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [drive, enabled, wanted, meaning, limit, key]);

  const shown = enabled && !!wanted && found.key === key ? found : NO_DRIVE;

  return {
    hits: shown.hits,
    more: shown.more,
    ready: !enabled || !wanted || drive === null || found.key === key,
  };
}

export function useSearch(book: Notebook, active: boolean) {
  const [query, setQuery] = useState(""),
    [reveal, setReveal] = useState<Reveal | null>(null),
    [returnTo, setReturnTo] = useState<SearchReturn | null>(null);
  const scrolled = useRef(0);
  const revealed = useCallback(() => setReveal(null), []);
  const { semantic, mode, setMode } = useSearchMode(book, active);
  const [chosenScope, setScope] = useState<SearchScope>("all");
  const { drive: driveBook, offered: driveOffered } = useSearchDrive(active);
  const scope = driveOffered ? chosenScope : "all";
  const restart = useCallback(() => {
    setQuery("");
    setMode(null);
    setScope("all");
    setReturnTo(null);
    scrolled.current = 0;
  }, [setMode]);
  const inBook = active && scope !== "drive";
  const words = useWordHits(book, query, inBook && mode !== "meaning");
  const meaning = useMeaningHits(book, query, inBook && mode !== "words");
  const drive = useDriveHits(
    driveBook,
    query,
    active && scope !== "workspace",
    mode !== "words" || !meaningAvailable(semantic),
    scope === "drive" ? PAGE_SIZE : DRIVE_GROUP,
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
    words.query === query.trim() &&
    meaning.query === query.trim() &&
    drive.ready;

  return {
    query,
    setQuery,
    hits,
    similar,
    drive,
    driveBook: driveBook ?? null,
    driveOffered,
    scope,
    setScope,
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
