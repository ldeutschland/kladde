import { useEffect, useState } from "react";
import { command } from "../platform/native";
import type { Turn } from "./marks";
import type { PdfSource } from "./pdfPages";

export interface PageLine {
  t: string;
  b: [number, number, number, number];
}

export interface PageText {
  rotation: Turn;
  lines: PageLine[];
}

const SETTLE_MS = 300;
const KEPT_PAGES = 48;
const TURNS: Turn[] = [0, 90, 180, 270];
const texts = new Map<string, Promise<PageText>>();

function isLine(value: unknown): value is PageLine {
  const line = value as Partial<PageLine> | null;

  return (
    typeof line?.t === "string" &&
    Array.isArray(line.b) &&
    line.b.length === 4 &&
    line.b.every((side) => typeof side === "number" && Number.isFinite(side))
  );
}

function textOf(value: unknown): PageText {
  const page = value as { r?: unknown; l?: unknown } | null;
  const rotation = TURNS.find((turn) => turn === page?.r) ?? 0;
  const lines = Array.isArray(page?.l) ? page.l.filter(isLine) : [];

  return { rotation, lines };
}

function pageText(source: PdfSource, index: number) {
  const key = [source.space, source.file, index].join(":");
  const known = texts.get(key);

  if (known) return known;
  const loading = command<unknown>("page_text", { ...source, index }).then(
    textOf,
    (): PageText => {
      texts.delete(key);

      return { rotation: 0, lines: [] };
    },
  );

  texts.set(key, loading);
  const oldest = texts.keys().next().value;

  if (texts.size > KEPT_PAGES && oldest !== undefined) texts.delete(oldest);

  return loading;
}

export function usePageText(source: PdfSource, index: number, wanted: boolean) {
  const [text, setText] = useState<PageText | null>(null);
  const { space, doc, file } = source;

  useEffect(() => {
    if (!wanted) return;
    let current = true;
    const settle = setTimeout(() => {
      void pageText({ space, doc, file }, index).then(
        (found) => current && setText(found),
      );
    }, SETTLE_MS);

    return () => {
      current = false;
      clearTimeout(settle);
    };
  }, [space, doc, file, index, wanted]);

  return wanted ? text : null;
}
