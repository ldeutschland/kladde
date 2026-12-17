import { useLayoutEffect, useState, type RefObject } from "react";
import {
  rowsInList,
  visibleRows,
  type Layout,
  type RowSpan,
} from "./driveLayout";

const WINDOW_FROM = 200;
const FIRST_ROWS = 40;

interface Metrics {
  rowHeight: number;
  columns: number;
  gap: number;
}

const UNMEASURED: Metrics = { rowHeight: 0, columns: 1, gap: 0 };

function measured(entries: HTMLElement, layout: Layout): Metrics | null {
  const first = entries.querySelector<HTMLElement>("[data-id]");

  if (!first) return null;
  const style = getComputedStyle(entries);
  const grid = layout === "grid";
  const gap = grid ? parseFloat(style.rowGap) || 0 : 0;
  const columns = grid
    ? Math.max(1, style.gridTemplateColumns.split(" ").filter(Boolean).length)
    : 1;

  return { rowHeight: first.offsetHeight + gap, columns, gap };
}

function sameSpan(a: RowSpan, b: RowSpan) {
  return a.first === b.first && a.last === b.last;
}

export function useWindowing(
  entriesRef: RefObject<HTMLElement | null>,
  count: number,
  layout: Layout,
  large: boolean,
) {
  const windowed = count >= WINDOW_FROM;
  const [span, setSpan] = useState<RowSpan>({ first: 0, last: FIRST_ROWS });
  const [metrics, setMetrics] = useState(UNMEASURED);

  useLayoutEffect(() => {
    const entries = entriesRef.current;
    const scroller = entries?.closest<HTMLElement>(".driveview");

    if (!windowed || !entries || !scroller) return;

    const measure = () => {
      const next = measured(entries, layout);

      if (!next) return;
      const top =
        scroller.getBoundingClientRect().top -
        entries.getBoundingClientRect().top;
      const rows = Math.ceil(count / next.columns);
      const shown = visibleRows(
        top,
        scroller.clientHeight,
        next.rowHeight,
        rows,
      );

      setMetrics((now) =>
        now.rowHeight === next.rowHeight &&
        now.columns === next.columns &&
        now.gap === next.gap
          ? now
          : next,
      );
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
  }, [entriesRef, windowed, count, layout, large]);

  if (!windowed) return null;
  const rows = Math.ceil(count / metrics.columns);

  return { span: rowsInList(span, rows), ...metrics };
}

export type Windowing = ReturnType<typeof useWindowing>;

export function scrollToEntry(
  entries: HTMLElement,
  windowing: Windowing,
  index: number,
) {
  const scroller = entries.closest<HTMLElement>(".driveview");

  if (!windowing || !scroller || !windowing.rowHeight) return;
  const row = Math.floor(index / windowing.columns);
  const offset =
    entries.getBoundingClientRect().top -
    scroller.getBoundingClientRect().top +
    scroller.scrollTop;

  scroller.scrollTop =
    offset + row * windowing.rowHeight - scroller.clientHeight / 3;
}
