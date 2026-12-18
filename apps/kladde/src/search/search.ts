import { command } from "../platform/native";

export interface SearchHit {
  doc: string;
  file: string | null;
  name: string;
  snippet: string;
  offset: number;
  page?: number;
  matched?: string;
  space?: string;
}

const MAX_TERMS = 16;
const FUSION_RANK = 60;

export function searchTerms(query: string) {
  return query
    .replaceAll('"', " ")
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, MAX_TERMS);
}

export function hitKey(hit: SearchHit) {
  return hit.doc + "/" + (hit.file ?? "");
}

export function fusedHits(lists: SearchHit[][]) {
  const ranked = new Map<string, { hit: SearchHit; score: number }>();

  for (const list of lists) {
    const counted = new Set<string>();

    for (const hit of list) {
      const key = hitKey(hit);

      if (counted.has(key)) continue;
      const seen = ranked.get(key);

      ranked.set(key, {
        hit: seen?.hit ?? hit,
        score: (seen?.score ?? 0) + 1 / (FUSION_RANK + counted.size),
      });
      counted.add(key);
    }
  }

  return [...ranked.values()]
    .sort((a, b) => b.score - a.score)
    .map((entry) => entry.hit);
}

export async function semanticContent(
  space: string,
  query: string,
  parent?: string,
  hidden?: string[],
) {
  try {
    return await command<SearchHit[]>("semantic_search", {
      space,
      query,
      parent,
      hidden,
    });
  } catch {
    return [];
  }
}

export function searchContent(space: string, query: string, parent?: string) {
  return command<{ hits: SearchHit[]; pending: number }>("search_content", {
    space,
    query,
    parent,
  });
}

export interface Passage {
  name: string;
  status: "ready" | "pending" | "partial" | "unsupported" | "unreadable";
  text: string;
  page?: number;
  next_offset: number | null;
}

export function readPassage(
  space: string,
  doc: string,
  file: string,
  offset: number,
  wait = false,
) {
  return command<Passage>("read_attachment", {
    space,
    doc,
    file,
    offset,
    wait,
  });
}

const sourceId = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

export function notebookCitation(value: unknown): SearchHit | null {
  if (!value || typeof value !== "object") return null;
  const hit = value as SearchHit;

  if (
    typeof hit.doc !== "string" ||
    !sourceId.test(hit.doc) ||
    (hit.file !== null &&
      (typeof hit.file !== "string" || !sourceId.test(hit.file))) ||
    typeof hit.name !== "string" ||
    hit.name.length > 255 ||
    typeof hit.snippet !== "string" ||
    hit.snippet.length > 320 ||
    !Number.isSafeInteger(hit.page) ||
    hit.page! < 0 ||
    hit.page! >= 1048576 ||
    !Number.isSafeInteger(hit.offset) ||
    hit.offset < 0 ||
    hit.offset > 8388608 ||
    (hit.space !== undefined &&
      (typeof hit.space !== "string" || !sourceId.test(hit.space)))
  )
    return null;

  return {
    ...(hit.space ? { space: hit.space } : {}),
    doc: hit.doc,
    file: hit.file,
    name: hit.name,
    snippet: hit.snippet,
    matched: hit.snippet,
    page: hit.page,
    offset: hit.offset,
  };
}
