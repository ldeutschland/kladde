import { useEffect, useRef, useState, type PointerEvent } from "react";
import { followPointer, type Pointer } from "./pointerDrag";

const SETTLE_MS = 180;
const CARD = ".boardcard[data-card]";
const COLUMN = ".column[data-column]";

export interface CardPlace {
  column: string;
  index: number;
}

export interface BoardDrag<Place> {
  id: string;
  place: Place;
  x: number;
  y: number;
  width: number;
  height: number;
  boardHeight: number;
  settling: boolean;
}

export type CardDrag = BoardDrag<CardPlace>;
export type ColumnDrag = BoardDrag<number>;

type Drop<Place> = (id: string, place: Place) => Promise<void> | void | null;

interface DragKind<Place> {
  item: string;
  slot: string;
  home: (board: HTMLElement, item: HTMLElement) => Place;
  placeAt: (board: HTMLElement, pointer: Pointer, id: string) => Place | null;
  drop: Drop<Place>;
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

function columnsOf(board: HTMLElement) {
  return [...board.querySelectorAll<HTMLElement>(COLUMN)];
}

function cardsOf(column: HTMLElement) {
  return [...column.querySelectorAll<HTMLElement>(CARD)];
}

function distanceTo(element: Element, x: number) {
  const box = element.getBoundingClientRect();

  return Math.max(box.left - x, x - box.right, 0);
}

function columnAt(board: HTMLElement, x: number) {
  if (distanceTo(board, x) > 0) return undefined;

  return columnsOf(board).sort(
    (a, b) => distanceTo(a, x) - distanceTo(b, x),
  )[0];
}

function cardHome(_board: HTMLElement, card: HTMLElement): CardPlace {
  const column = card.closest<HTMLElement>(COLUMN);

  return {
    column: column?.dataset.column ?? "",
    index: column ? cardsOf(column).indexOf(card) : 0,
  };
}

function cardPlace(
  board: HTMLElement,
  pointer: Pointer,
  id: string,
): CardPlace | null {
  const column = columnAt(board, pointer.x);

  if (!column) return null;
  const others = cardsOf(column).filter((card) => card.dataset.card !== id);

  return {
    column: column.dataset.column ?? "",
    index: slotAt(others, pointer.y, "y"),
  };
}

function columnHome(board: HTMLElement, column: HTMLElement) {
  return columnsOf(board).indexOf(column);
}

function columnPlace(board: HTMLElement, pointer: Pointer, label: string) {
  const others = columnsOf(board).filter(
    (column) => column.dataset.column !== label,
  );

  return slotAt(others, pointer.x, "x");
}

function pause(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function liftedAt<Place>(
  board: HTMLElement,
  item: HTMLElement,
  id: string,
  place: Place,
): BoardDrag<Place> {
  const box = item.getBoundingClientRect();

  return {
    id,
    place,
    x: box.left,
    y: box.top,
    width: box.width,
    height: box.height,
    boardHeight: board.offsetHeight,
    settling: false,
  };
}

function useBoardDrag<Place>(kind: DragKind<Place>) {
  const [drag, setDrag] = useState<BoardDrag<Place> | null>(null);
  const cancel = useRef<(() => void) | null>(null);
  const dragged = useRef(false);

  useEffect(() => () => cancel.current?.(), []);

  function clear() {
    cancel.current = null;
    setDrag(null);
    setTimeout(() => {
      dragged.current = false;
    });
  }

  function settle(board: HTMLElement, at: BoardDrag<Place>) {
    const slot = board.querySelector(kind.slot)?.getBoundingClientRect();

    setDrag({
      ...at,
      x: slot?.left ?? at.x,
      y: slot?.top ?? at.y,
      settling: true,
    });

    return Promise.all([kind.drop(at.id, at.place), pause(SETTLE_MS)]);
  }

  function start(e: PointerEvent<HTMLElement>, id: string) {
    const board = e.currentTarget.closest<HTMLElement>(".board");
    const item = e.currentTarget.closest<HTMLElement>(kind.item);

    if (e.button !== 0 || cancel.current || !board || !item) return;
    const lifted = liftedAt(board, item, id, kind.home(board, item));
    let current: BoardDrag<Place> | null = null;
    let settled: Promise<unknown> | null = null;

    cancel.current = followPointer(e, board, {
      begin: () => {
        dragged.current = true;
      },
      move: (pointer) => {
        current = {
          ...lifted,
          x: lifted.x + pointer.dx,
          y: lifted.y + pointer.dy,
          place: kind.placeAt(board, pointer, id) ?? lifted.place,
        };
        setDrag(current);
      },
      release: () => {
        if (current) settled = settle(board, current);
      },
      finish: () => {
        if (settled) void settled.finally(clear);
        else clear();
      },
    });
  }

  return { drag, start, wasDragged: () => dragged.current };
}

export function useCardDrag(drop: Drop<CardPlace>) {
  return useBoardDrag<CardPlace>({
    item: CARD,
    slot: ".cardslot",
    home: cardHome,
    placeAt: cardPlace,
    drop,
  });
}

export function useColumnDrag(drop: Drop<number>) {
  const { drag, start } = useBoardDrag<number>({
    item: COLUMN,
    slot: ".column[data-lifted]",
    home: columnHome,
    placeAt: columnPlace,
    drop,
  });

  return { columnDrag: drag, startColumn: start };
}
