import { useCallback, useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { command } from "../platform/native";
import type { Notebook } from "../notebook/notebook";
import type { T, Word } from "../locale/locale";

export const SEARCH_MODEL_ID = "embeddinggemma-2-270m";
export const SEARCH_MODES = ["words", "meaning", "both"] as const;

export type SearchMode = (typeof SEARCH_MODES)[number];
export type SearchPart = Exclude<SearchMode, "both">;
export type SemanticPhase =
  | "unsupported"
  | "off"
  | "model"
  | "paused"
  | "failed"
  | "indexing"
  | "waiting"
  | "ready";

export interface SemanticStatus {
  supported: boolean;
  enabled: boolean;
  paused: boolean;
  installed: boolean;
  phase: SemanticPhase;
  done: number;
  total: number;
  passages: number;
  failure: string;
}

const MODE_KEY = "searchMode";
const DEFAULT_MODE: SearchMode = "both";
const POLL_MS = 1500;
const PERCENT = 100;
const MODE_WORDS: Record<SearchMode, Word> = {
  words: "searchWords",
  meaning: "searchMeaning",
  both: "searchBoth",
};
const PHASE_WORDS: Record<SemanticPhase, Word> = {
  unsupported: "semanticUnsupported",
  off: "semanticOff",
  model: "semanticNeedsModel",
  paused: "semanticPaused",
  failed: "semanticFailed",
  indexing: "semanticIndexing",
  waiting: "semanticWaiting",
  ready: "semanticReady",
};
const SHOWS_PERCENT = new Set<SemanticPhase>(["indexing", "paused"]);
const COMPLETE_PHASES = new Set<SemanticPhase>(["ready", "waiting"]);

function knownMode(value: unknown): value is SearchMode {
  return SEARCH_MODES.includes(value as SearchMode);
}

export function modeWord(mode: SearchMode) {
  return MODE_WORDS[mode];
}

export function searchesBy(mode: SearchMode, part: SearchPart) {
  return mode === "both" || mode === part;
}

export function toggledMode(mode: SearchMode, part: SearchPart): SearchMode {
  if (mode === "both") return part === "words" ? "meaning" : "words";

  return mode === part ? mode : "both";
}

export function defaultSearchMode(book: Notebook): SearchMode {
  const stored = book.settings.get(MODE_KEY);

  return knownMode(stored) ? stored : DEFAULT_MODE;
}

export function setDefaultSearchMode(book: Notebook, mode: SearchMode) {
  if (knownMode(mode)) book.settings.set(MODE_KEY, mode);
}

export function meaningAvailable(status: SemanticStatus | null) {
  return !!status?.supported && status.enabled && status.installed;
}

function meaningReady(status: SemanticStatus | null) {
  return (
    !!status &&
    meaningAvailable(status) &&
    COMPLETE_PHASES.has(status.phase) &&
    status.passages > 0
  );
}

export function searchMode(
  status: SemanticStatus | null,
  chosen: SearchMode | null,
  preferred: SearchMode,
): SearchMode {
  if (!meaningAvailable(status)) return "words";
  if (chosen) return chosen;

  return preferred === "meaning" && !meaningReady(status) ? "both" : preferred;
}

export function indexPercent(status: SemanticStatus) {
  if (!status.total) return PERCENT;

  return Math.floor((status.done / status.total) * PERCENT);
}

export function semanticLabel(status: SemanticStatus, t: T) {
  const label = t(PHASE_WORDS[status.phase]);

  return SHOWS_PERCENT.has(status.phase)
    ? label + " · " + indexPercent(status) + " %"
    : label;
}

export async function semanticStatus(space: string) {
  if (!isTauri()) return null;

  try {
    return await command<SemanticStatus>("semantic_status", { space });
  } catch {
    return null;
  }
}

export function setSemantic(space: string, enabled: boolean) {
  return command("semantic_set", { space, enabled });
}

export function pauseSemantic(paused: boolean) {
  return command("semantic_pause", { paused });
}

export function rebuildSemantic(space: string) {
  return command("semantic_rebuild", { space });
}

interface KnownStatus {
  space: string;
  status: SemanticStatus;
}

export function useSemanticStatus(space: string, active = true) {
  const [known, setKnown] = useState<KnownStatus | null>(null);
  const status = known?.space === space ? known.status : null;
  const keep = useCallback(
    (next: SemanticStatus | null) => {
      if (next) setKnown({ space, status: next });
    },
    [space],
  );
  const refresh = useCallback(
    async () => keep(await semanticStatus(space)),
    [space, keep],
  );

  useEffect(() => {
    if (!active) return;
    let alive = true;
    const load = async () => {
      const next = await semanticStatus(space);

      if (alive) keep(next);
    };

    void load();
    const timer = setInterval(() => void load(), POLL_MS);

    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [space, active, keep]);

  return { status, loading: !status && isTauri(), refresh };
}
