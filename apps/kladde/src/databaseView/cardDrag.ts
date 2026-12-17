import { useEffect, useRef, useState, type PointerEvent } from "react";
import { followPointer, type Pointer } from "./pointerDrag";

export interface CardDrag {
  id: string;
  x: number;
  y: number;
  width: number;
  column: string | null;
  index: number;
}

export interface ColumnDrag {
  label: string;
  x: number;
  y: number;
  width: number;
  index: number;
}

function middle(element: Element, axis: "x" | "y") {
  const box = element.getBoundingClientRect();

  return axis === "x" ? (box.left + box.right) / 2 : (box.top + box.bottom) / 2;
}

function slotAt(elements: Element[], position: number, axis: "x" | "y") {
  const index = elements.findIndex(
    (element) => position < middle(element, axis),
  );

  return index < 0 ? elements.length : index;
}

function columnsOf(board: HTMLElement | null) {
  return [...(board?.querySelectorAll<HTMLElement>("[data-column]") ?? [])];
}

function columnAt(board: HTMLElement | null, x: number) {
  return columnsOf(board).find((column) => {
    const box = column.getBoundingClientRect();

    return x >= box.left && x <= box.right;
  });
}

function cardTarget(board: HTMLElement | null, pointer: Pointer, id: string) {
  const column = columnAt(board, pointer.x);

  if (!column) return { column: null, index: 0 };
  const cards = [
    ...column.querySelectorAll<HTMLElement>(".boardcard[data-card]"),
  ].filter((card) => card.dataset.card !== id);

  return {
    column: column.dataset.column ?? "",
    index: slotAt(cards, pointer.y, "y"),
  };
}

function columnTarget(board: HTMLElement | null, x: number, label: string) {
  const others = columnsOf(board).filter(
    (column) => column.dataset.column !== label,
  );

  return slotAt(others, x, "x");
}

function useDragState<T>() {
  const [drag, setDrag] = useState<T | null>(null);
  const cancel = useRef<(() => void) | null>(null);

  useEffect(() => () => cancel.current?.(), []);

  return { drag, setDrag, cancel };
}

export function useCardDrag(
  drop: (id: string, column: string, index: number) => void,
) {
  const { drag, setDrag, cancel } = useDragState<CardDrag>();
  const dragged = useRef(false);

  function start(e: PointerEvent<HTMLElement>, id: string) {
    if (e.button !== 0 || cancel.current) return;
    const board = e.currentTarget.closest<HTMLElement>(".board");
    const card = e.currentTarget.getBoundingClientRect();
    let target: ReturnType<typeof cardTarget> | null = null;

    cancel.current = followPointer(e, board, {
      begin: () => {
        dragged.current = true;
      },
      move: (pointer) => {
        target = cardTarget(board, pointer, id);
        setDrag({
          id,
          x: card.left + pointer.dx,
          y: card.top + pointer.dy,
          width: card.width,
          ...target,
        });
      },
      release: () => {
        if (target?.column != null) drop(id, target.column, target.index);
      },
      finish: () => {
        cancel.current = null;
        setDrag(null);
        setTimeout(() => {
          dragged.current = false;
        });
      },
    });
  }

  return { drag, start, wasDragged: () => dragged.current };
}

export function useColumnDrag(drop: (label: string, index: number) => void) {
  const { drag, setDrag, cancel } = useDragState<ColumnDrag>();

  function start(e: PointerEvent<HTMLElement>, label: string) {
    if (e.button !== 0 || cancel.current) return;
    const board = e.currentTarget.closest<HTMLElement>(".board");
    const head = e.currentTarget.getBoundingClientRect();
    let index: number | null = null;

    cancel.current = followPointer(e, board, {
      begin: () => {},
      move: (pointer) => {
        index = columnTarget(board, pointer.x, label);
        setDrag({
          label,
          x: head.left + pointer.dx,
          y: head.top + pointer.dy,
          width: head.width,
          index,
        });
      },
      release: () => {
        if (index !== null) drop(label, index);
      },
      finish: () => {
        cancel.current = null;
        setDrag(null);
      },
    });
  }

  return { columnDrag: drag, startColumn: start };
}
