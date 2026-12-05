import { useRef, useState, type PointerEvent, type RefObject } from "react";
import { NOTHING, type Selection } from "./driveSelection";

export interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface Point {
  x: number;
  y: number;
}

interface Start extends Point {
  base: string[];
}

export function boxBetween(a: Point, b: Point): Box {
  return {
    left: Math.min(a.x, b.x),
    top: Math.min(a.y, b.y),
    width: Math.abs(a.x - b.x),
    height: Math.abs(a.y - b.y),
  };
}

export function touching(box: Box, rect: Box) {
  return (
    rect.left < box.left + box.width &&
    box.left < rect.left + rect.width &&
    rect.top < box.top + box.height &&
    box.top < rect.top + rect.height
  );
}

function touchedIds(area: HTMLElement, box: Box) {
  return [...area.querySelectorAll<HTMLElement>("[data-id]")]
    .filter((entry) => touching(box, entry.getBoundingClientRect()))
    .flatMap((entry) => entry.dataset.id ?? []);
}

export function useMarquee(
  areaRef: RefObject<HTMLElement | null>,
  selection: Selection,
  select: (next: Selection) => void,
) {
  const [box, setBox] = useState<Box | null>(null);
  const start = useRef<Start | null>(null);
  const end = (e: PointerEvent<HTMLElement>) => {
    if (!start.current) return;
    start.current = null;
    setBox(null);
    e.currentTarget.releasePointerCapture(e.pointerId);
  };

  return {
    box,
    handlers: {
      onPointerDown: (e: PointerEvent<HTMLElement>) => {
        const onEntry =
          e.target instanceof Element && e.target.closest("[data-id]");

        if (e.button !== 0 || onEntry) return;
        const adding = e.metaKey || e.ctrlKey || e.shiftKey;

        start.current = {
          x: e.clientX,
          y: e.clientY,
          base: adding ? selection.ids : [],
        };
        e.currentTarget.setPointerCapture(e.pointerId);
        if (!adding) select(NOTHING);
      },
      onPointerMove: (e: PointerEvent<HTMLElement>) => {
        const from = start.current;
        const area = areaRef.current;

        if (!from || !area) return;
        const drawn = boxBetween(from, { x: e.clientX, y: e.clientY });
        const touched = touchedIds(area, drawn);
        const origin = area.getBoundingClientRect();

        select({
          ids: [...new Set([...from.base, ...touched])],
          anchor: touched[0] ?? null,
        });
        setBox({
          ...drawn,
          left: drawn.left - origin.left,
          top: drawn.top - origin.top,
        });
      },
      onPointerUp: end,
      onPointerCancel: end,
    },
  };
}
