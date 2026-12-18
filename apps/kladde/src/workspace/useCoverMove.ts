import { useRef, useState, type PointerEvent } from "react";
import type { Notebook, Page } from "../notebook/notebook";
import { coverPosition, hiddenHeight, shiftedPosition } from "./coverPosition";

const SAVED_STEPS = 10;

export function useCoverMove(book: Notebook, page: Page) {
  const [moving, setMoving] = useState<number | null>(null);
  const grabbed = useRef<{ y: number; start: number } | null>(null);

  function grab(e: PointerEvent<HTMLElement>) {
    if (moving === null || e.button !== 0) return;
    if ((e.target as Element).closest("button")) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    grabbed.current = { y: e.clientY, start: moving };
  }

  function slide(e: PointerEvent<HTMLElement>) {
    const image =
      e.currentTarget.querySelector<HTMLImageElement>(".coverimage");
    const from = grabbed.current;

    if (!from || !image) return;
    setMoving(
      shiftedPosition(from.start, e.clientY - from.y, hiddenHeight(image)),
    );
  }

  function save() {
    if (moving !== null)
      void book.change(page.id, {
        coverPosition: Math.round(moving * SAVED_STEPS) / SAVED_STEPS,
      });
    setMoving(null);
  }

  const letGo = () => {
    grabbed.current = null;
  };

  return {
    moving: moving !== null,
    position: moving ?? coverPosition(page),
    start: () => setMoving(coverPosition(page)),
    cancel: () => setMoving(null),
    save,
    handlers: {
      onPointerDown: grab,
      onPointerMove: slide,
      onPointerUp: letGo,
      onPointerCancel: letGo,
    },
  };
}

export type CoverMove = ReturnType<typeof useCoverMove>;
