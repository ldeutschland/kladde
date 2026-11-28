import { useCallback, useEffect, useState } from "react";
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
  useSemanticStatus,
  type SearchMode,
} from "../search/semantic";

const SEARCH_DELAY_MS = 80;
const MEANING_DELAY_MS = 250;
const PENDING_RETRY_MS = 1200;
const NO_MATCHES = { hits: [] as SearchHit[], pending: 0 };

export function resultKey(query: string, mode: SearchMode) {
  return mode + "\n" + query.trim();
}

function similarOnly(exact: SearchHit[], similar: SearchHit[]) {
  const found = new Set(exact.map(hitKey));

  return new Set(similar.map(hitKey).filter((key) => !found.has(key)));
}

async function matches(book: Notebook, query: string, mode: SearchMode) {
  const [exact, similar] = await Promise.all([
    mode === "meaning" ? NO_MATCHES : searchContent(book.id, query),
    mode === "words" ? [] : semanticContent(book.id, query),
  ]);

  return {
    hits: fusedHits([exact.hits, similar]),
    similar: similarOnly(exact.hits, similar),
    pending: exact.pending,
  };
}

function useSearchMode(book: Notebook, active: boolean) {
  const semantic = useSemanticStatus(book.id, active).status;
  const [chosen, setMode] = useState<SearchMode>(() => defaultSearchMode(book));
  const mode = meaningAvailable(semantic) ? chosen : "words";

  useEffect(() => {
    if (active) setMode(defaultSearchMode(book));
  }, [active, book]);

  return { semantic, mode, setMode };
}

export function useSearch(book: Notebook, active: boolean) {
  const [query, setQuery] = useState(""),
    [hits, setHits] = useState<SearchHit[]>([]),
    [similar, setSimilar] = useState<Set<string>>(new Set()),
    [hitsFor, setHitsFor] = useState(""),
    [indexPending, setIndexPending] = useState(0),
    [error, setError] = useState(""),
    [reveal, setReveal] = useState<Reveal | null>(null);
  const revealed = useCallback(() => setReveal(null), []);
  const { semantic, mode, setMode } = useSearchMode(book, active);

  useEffect(() => {
    if (!active || !query.trim()) return;
    let current = true;

    setError("");

    async function refresh() {
      try {
        await book.flush();
        const found = await matches(book, query.trim(), mode);

        if (!current) return;
        setHits(found.hits);
        setSimilar(found.similar);
        setHitsFor(resultKey(query, mode));
        setIndexPending(found.pending);
        if (found.pending) timer = setTimeout(refresh, PENDING_RETRY_MS);
      } catch (problem) {
        if (current) setError(String(problem));
      }
    }

    const delay = mode === "words" ? SEARCH_DELAY_MS : MEANING_DELAY_MS;
    let timer = setTimeout(refresh, delay);

    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [active, query, book, mode]);

  return {
    query,
    setQuery,
    hits,
    similar,
    hitsFor,
    mode,
    setMode,
    semantic,
    indexPending,
    error,
    reveal,
    setReveal,
    revealed,
  };
}

export type Search = ReturnType<typeof useSearch>;
