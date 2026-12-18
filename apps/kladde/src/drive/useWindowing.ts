import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import type { Layout } from "./driveLayout";
import {
  entryRows,
  rowOfEntry,
  rowOffsets,
  rowsInList,
  visibleSpan,
  type EntryRow,
  type RowSizes,
  type RowSpan,
  type Section,
} from "./driveRows";

const WINDOW_FROM = 200;
const FIRST_ROWS = 40;
const HEAD = ".drivegrouphead";
const SCROLLER = ".driveview";

interface Metrics extends RowSizes {
  columns: number;
}

export interface Windowed {
  rows: EntryRow[];
  span: RowSpan;
  offsets: number[];
  gap: number;
}

export type Windowing = Windowed | null;

const UNMEASURED: Metrics = { item: 0, head: 0, gap: 0, columns: 1 };

export function columnsIn(entries: HTMLElement, layout: Layout) {
  if (layout !== "grid") return 1;
  const tracks = getComputedStyle(entries).gridTemplateColumns.split(" ");

  return Math.max(1, tracks.filter(Boolean).length);
}

function measured(
  entries: HTMLElement,
  layout: Layout,
  known: Metrics,
): Metrics | null {
  const first = entries.querySelector<HTMLElement>("[data-id]");

  if (!first) return null;
  const head = entries.querySelector<HTMLElement>(HEAD);
  const gap =
    layout === "grid" ? parseFloat(getComputedStyle(entries).rowGap) || 0 : 0;

  return {
    item: first.offsetHeight,
    head: head?.offsetHeight ?? known.head,
    gap,
    columns: columnsIn(entries, layout),
  };
}

function sameMetrics(a: Metrics, b: Metrics) {
  return (
    a.item === b.item &&
    a.head === b.head &&
    a.gap === b.gap &&
    a.columns === b.columns
  );
}

function sameSpan(a: RowSpan, b: RowSpan) {
  return a.first === b.first && a.last === b.last;
}

export function sectionsShape(sections: Section[]) {
  return sections
    .map((section) => (section.head?.key ?? "") + ":" + section.count)
    .join(",");
}

function sectionCount(sections: Section[]) {
  return sections.reduce((sum, section) => sum + section.count, 0);
}

function shownSpan(
  entries: HTMLElement,
  scroller: HTMLElement,
  offsets: number[],
) {
  const top =
    scroller.getBoundingClientRect().top - entries.getBoundingClientRect().top;

  return visibleSpan(offsets, top, scroller.clientHeight);
}

export function useWindowing(
  entriesRef: RefObject<HTMLElement | null>,
  sections: Section[],
  layout: Layout,
  large: boolean,
): Windowing {
  const windowed = sectionCount(sections) >= WINDOW_FROM;
  const shape = sectionsShape(sections);
  const [metrics, setMetrics] = useState(UNMEASURED);
  const [span, setSpan] = useState<RowSpan>({ first: 0, last: FIRST_ROWS });
  const latest = useRef({ sections, metrics });

  latest.current = { sections, metrics };

  useLayoutEffect(() => {
    const entries = entriesRef.current;
    const scroller = entries?.closest<HTMLElement>(SCROLLER);

    if (!windowed || !entries || !scroller) return;

    const measure = () => {
      const next = measured(entries, layout, latest.current.metrics);

      if (!next) return;
      const rows = entryRows(latest.current.sections, next.columns);
      const shown = shownSpan(entries, scroller, rowOffsets(rows, next));

      setMetrics((now) => (sameMetrics(now, next) ? now : next));
      setSpan((now) => (sameSpan(now, shown) ? now : shown));
    };
    const observer = new ResizeObserver(measure);

    measure();
    scroller.addEventListener("scroll", measure, { passive: true });
    observer.observe(scroller);

    return () => {
      scroller.removeEventListener("scroll", measure);
      observer.disconnect();
    };
  }, [entriesRef, windowed, shape, layout, large]);

  const rows = useMemo(
    () => entryRows(sections, metrics.columns),
    [shape, metrics.columns],
  );
  const offsets = useMemo(() => rowOffsets(rows, metrics), [rows, metrics]);

  if (!windowed) return null;

  return {
    rows,
    span: rowsInList(span, rows.length),
    offsets,
    gap: metrics.gap,
  };
}

export function scrollToEntry(
  entries: HTMLElement,
  windowing: Windowing,
  index: number,
) {
  const scroller = entries.closest<HTMLElement>(SCROLLER);

  if (!windowing || !scroller) return;
  const row = rowOfEntry(windowing.rows, index);

  if (row < 0) return;
  const offset =
    entries.getBoundingClientRect().top -
    scroller.getBoundingClientRect().top +
    scroller.scrollTop;

  scroller.scrollTop =
    offset + windowing.offsets[row] - scroller.clientHeight / 3;
}
