import {
  useRef,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
} from "react";
import { ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { localDate } from "../database/rules";
import {
  useCardDrag,
  useColumnDrag,
  type CardDrag,
  type ColumnDrag,
} from "./cardDrag";
import { type Row } from "../database/types";
import { Cell } from "./Cell";
import { boardColumns, type Arranged } from "./arrange";
import { cardMove, type CardMove } from "./boardMoves";
import type { RowActions, ViewContext } from "./types";

export const CARD_STEP = 60;
const MOVE_KEYS = new Map<string, [number, number]>([
  ["ArrowUp", [0, -1]],
  ["ArrowDown", [0, 1]],
  ["ArrowLeft", [-1, 0]],
  ["ArrowRight", [1, 0]],
]);
const MOVE_SHORTCUTS = "Alt+ArrowUp Alt+ArrowDown Alt+ArrowLeft Alt+ArrowRight";

type Side = "before" | "after";

function CardContent({
  row,
  arranged,
  context,
}: {
  row: Row;
  arranged: Arranged;
  context: ViewContext;
}) {
  return (
    <>
      <strong>{row.title || context.t("untitled")}</strong>
      {arranged.visible
        .filter((f) => f.id !== arranged.group && row.values[f.id])
        .slice(0, 3)
        .map((f) => (
          <span className="values" key={f.id}>
            <Cell
              field={f}
              row={row}
              book={context.book}
              today={context.today}
            />
          </span>
        ))}
    </>
  );
}

function FloatingCard({
  drag,
  result,
  arranged,
  context,
}: {
  drag: CardDrag | null;
  result: Row[];
  arranged: Arranged;
  context: ViewContext;
}) {
  const dragged = drag && result.find((r) => r.id === drag.id);

  if (!drag || !dragged) return null;

  return (
    <div
      className="boardcard floating"
      aria-hidden="true"
      style={{ left: drag.x, top: drag.y, width: drag.width }}
    >
      <CardContent row={dragged} arranged={arranged} context={context} />
    </div>
  );
}

function ColumnTag({ label, board }: { label: string; board: BoardScope }) {
  const options = board.arranged.groupField?.options ?? [];

  return (
    <span className="tag" data-color={options.indexOf(label) % 9}>
      {label || board.context.t("emptyGroup")}
    </span>
  );
}

function FloatingColumn({ board }: { board: BoardScope }) {
  const drag = board.columnDrag;

  if (!drag) return null;

  return (
    <div
      className="columnfloat"
      aria-hidden="true"
      style={{ left: drag.x, top: drag.y, width: drag.width }}
    >
      <ColumnTag label={drag.label} board={board} />
    </div>
  );
}

interface BoardProps {
  context: ViewContext;
  arranged: Arranged;
  result: Row[];
  actions: RowActions;
  cardLimit: number;
  setCardLimit: (limit: number) => void;
  create: (value: string) => void;
  moveCard: (move: CardMove) => Promise<void>;
  arrangeColumns: (labels: string[]) => void;
}

type BoardScope = BoardProps &
  ReturnType<typeof useCardDrag> &
  ReturnType<typeof boardMoves> & {
    columnDrag: ColumnDrag | null;
    startColumn: (e: PointerEvent<HTMLElement>, label: string) => void;
    columnLine: { label: string; side: Side } | null;
  };

function cardLine(drag: CardDrag | null, label: string, shown: Row[]) {
  if (!drag || drag.column !== label) return null;
  if (shown.findIndex((row) => row.id === drag.id) === drag.index) return null;
  const rest = shown.filter((row) => row.id !== drag.id);
  const before = rest[drag.index];

  if (before) return { id: before.id, side: "before" as const };
  const last = rest.at(-1);

  return last ? { id: last.id, side: "after" as const } : null;
}

function lineBetweenColumns(drag: ColumnDrag | null, columns: string[]) {
  if (!drag || columns.indexOf(drag.label) === drag.index) return null;
  const others = columns.filter((label) => label !== drag.label);
  const before = others[drag.index];

  if (before !== undefined) return { label: before, side: "before" as const };
  const last = others.at(-1);

  return last === undefined ? null : { label: last, side: "after" as const };
}

function BoardCard({
  row,
  label,
  line,
  board,
}: {
  row: Row;
  label: string;
  line: ReturnType<typeof cardLine>;
  board: BoardScope;
}) {
  const { context, arranged, actions, drag } = board;

  return (
    <button
      className="boardcard"
      data-card={row.id}
      data-tint={actions.tint(row)}
      data-lifted={drag?.id === row.id || undefined}
      data-drop={line?.id === row.id ? line.side : undefined}
      aria-keyshortcuts={MOVE_SHORTCUTS}
      onPointerDown={(e) => board.start(e, row.id)}
      onKeyDown={(e) => board.keyMove(e, row.id, label)}
      onClick={() => {
        if (!board.wasDragged()) actions.open(row.id);
      }}
      onContextMenu={actions.menu(row.id)}
    >
      <CardContent row={row} arranged={arranged} context={context} />
    </button>
  );
}

function BoardColumn({ label, board }: { label: string; board: BoardScope }) {
  const { context, arranged, result, cardLimit, drag, columnLine } = board;
  const { t } = context;
  const cards = arranged.grouped.get(label) ?? [];
  const shown = cards.slice(0, cardLimit);
  const line = cardLine(drag, label, shown);
  const dragged = drag && result.find((r) => r.id === drag.id);
  const over =
    !!dragged &&
    drag.column === label &&
    (dragged.values[arranged.group] ?? "") !== label;

  return (
    <section
      className="column"
      data-column={label}
      data-over={over || undefined}
      data-lifted={board.columnDrag?.label === label || undefined}
      data-drop={columnLine?.label === label ? columnLine.side : undefined}
    >
      <header onPointerDown={(e) => board.startColumn(e, label)}>
        <ColumnTag label={label} board={board} />
        <span className="count">{cards.length}</span>
      </header>
      {shown.map((r) => (
        <BoardCard key={r.id} row={r} label={label} line={line} board={board} />
      ))}
      {cards.length > cardLimit && (
        <button
          className="more"
          onClick={() => board.setCardLimit(cardLimit + CARD_STEP)}
        >
          {t("next")}
        </button>
      )}
      <button className="columnadd" onClick={() => board.create(label)}>
        <Plus size={16} />
        {t("newShort")}
      </button>
    </section>
  );
}

function steppedTarget(
  arranged: Arranged,
  columns: string[],
  card: { id: string; label: string },
  [dx, dy]: [number, number],
): [string, number] | null {
  const cards = arranged.grouped.get(card.label) ?? [];
  const from = cards.findIndex((row) => row.id === card.id);

  if (from < 0) return null;
  if (dy)
    return from + dy >= 0 && from + dy < cards.length
      ? [card.label, from + dy]
      : null;
  const column = columns[columns.indexOf(card.label) + dx];

  if (column === undefined) return null;

  return [column, Math.min(from, (arranged.grouped.get(column) ?? []).length)];
}

function refocus(board: HTMLElement | null, id: string) {
  requestAnimationFrame(() =>
    board
      ?.querySelector<HTMLElement>(`[data-card="${CSS.escape(id)}"]`)
      ?.focus(),
  );
}

function boardMoves(
  props: BoardProps,
  columns: string[],
  element: RefObject<HTMLDivElement | null>,
) {
  const { arranged, result } = props;
  const columnOf = (id: string) => {
    const row = result.find((candidate) => candidate.id === id);

    return row ? (row.values[arranged.group] ?? "") : null;
  };
  const moved = (id: string, column: string, index: number) => {
    const from = columnOf(id);
    const move =
      from === null ? null : cardMove(arranged, id, from, column, index);

    return move ? props.moveCard(move) : null;
  };

  return {
    dropCard: (id: string, column: string, index: number) =>
      void moved(id, column, index),
    dropColumn: (label: string, index: number) => {
      const next = columns.filter((column) => column !== label);

      next.splice(index, 0, label);
      if (next.some((column, i) => column !== columns[i]))
        props.arrangeColumns(next);
    },
    keyMove: (e: KeyboardEvent<HTMLElement>, id: string, label: string) => {
      const step = e.altKey ? MOVE_KEYS.get(e.key) : undefined;

      if (!step) return;
      e.preventDefault();
      const target = steppedTarget(arranged, columns, { id, label }, step);
      const moving = target && moved(id, ...target);

      if (moving) void moving.then(() => refocus(element.current, id));
    },
  };
}

export function BoardView(props: BoardProps) {
  const { arranged, context } = props;
  const element = useRef<HTMLDivElement>(null);
  const columns = boardColumns(arranged, context.active.columns);
  const moves = boardMoves(props, columns, element);
  const cardDrag = useCardDrag(moves.dropCard);
  const { columnDrag, startColumn } = useColumnDrag(moves.dropColumn);
  const board: BoardScope = {
    ...props,
    ...cardDrag,
    ...moves,
    columnDrag,
    startColumn,
    columnLine: lineBetweenColumns(columnDrag, columns),
  };

  return (
    <div
      ref={element}
      className="board"
      data-dragging={!!(cardDrag.drag || columnDrag) || undefined}
    >
      {columns.map((label) => (
        <BoardColumn key={label} label={label} board={board} />
      ))}
      <FloatingCard
        drag={cardDrag.drag}
        result={props.result}
        arranged={arranged}
        context={context}
      />
      <FloatingColumn board={board} />
    </div>
  );
}

function CalendarHead({
  first,
  context,
  shift,
  showToday,
}: {
  first: Date;
  context: ViewContext;
  shift: (delta: number) => void;
  showToday: () => void;
}) {
  const { t } = context;
  const lang = document.documentElement.lang;

  return (
    <div className="calhead">
      <strong>
        {new Intl.DateTimeFormat(lang, {
          month: "long",
          year: "numeric",
        }).format(first)}
      </strong>
      <button aria-label={t("previous")} onClick={() => shift(-1)}>
        <ChevronLeft size={16} />
      </button>
      <button onClick={showToday}>{t("today")}</button>
      <button aria-label={t("next")} onClick={() => shift(1)}>
        <ChevronRight size={16} />
      </button>
    </div>
  );
}

function weekdayName(lang: string, index: number) {
  return new Intl.DateTimeFormat(lang, { weekday: "short" }).format(
    new Date(2024, 0, 1 + index),
  );
}

export function CalendarView({
  context,
  arranged,
  actions,
  month,
  setMonth,
  create,
}: {
  context: ViewContext;
  arranged: Arranged;
  actions: RowActions;
  month: string;
  setMonth: (month: string) => void;
  create: (value: string) => void;
}) {
  const { t } = context;
  const [year, monthNumber] = month.split("-").map(Number);
  const first = new Date(year, monthNumber - 1, 1);
  const days = new Date(year, monthNumber, 0).getDate();
  const blanks = (first.getDay() + 6) % 7;
  const today = localDate(new Date());
  const lang = document.documentElement.lang;
  const shift = (delta: number) =>
    setMonth(localDate(new Date(year, monthNumber - 1 + delta, 1)).slice(0, 7));

  return (
    <div className="calendarview">
      <CalendarHead
        first={first}
        context={context}
        shift={shift}
        showToday={() => setMonth(today.slice(0, 7))}
      />
      <div className="calendar">
        {Array.from({ length: 7 }, (_, i) => (
          <b className="weekday" key={"w" + i}>
            {weekdayName(lang, i)}
          </b>
        ))}
        {Array.from({ length: blanks }, (_, i) => (
          <span className="blank" key={"b" + i} />
        ))}
        {Array.from({ length: days }, (_, i) => {
          const key = month + "-" + String(i + 1).padStart(2, "0");

          return (
            <section key={key} data-today={key === today}>
              <header>
                <button
                  className="dayadd"
                  aria-label={t("newShort") + " " + key}
                  onClick={() => create(key)}
                >
                  <Plus size={14} />
                </button>
                <span className="daynumber">{i + 1}</span>
              </header>
              {(arranged.grouped.get(key) ?? []).map((r) => (
                <button
                  className="event"
                  key={r.id}
                  onClick={() => actions.open(r.id)}
                  onContextMenu={actions.menu(r.id)}
                >
                  {r.title || t("untitled")}
                </button>
              ))}
            </section>
          );
        })}
      </div>
    </div>
  );
}
