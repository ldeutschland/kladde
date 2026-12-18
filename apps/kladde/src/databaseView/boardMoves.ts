import type { T } from "../locale/locale";
import type { Ask } from "../ui/dialog";
import { views } from "../database/fields";
import { orderLike, placeRow, type Placement } from "../database/rowOrder";
import {
  MANUAL_ORDER,
  type Field,
  type Row,
  type View,
} from "../database/types";
import type { Arranged } from "./arrange";
import { storeValue, type RowStore } from "./rowEdits";
import { changeView } from "./viewEdits";

export interface CardMove {
  id: string;
  column: string;
  place: Placement;
  within: boolean;
}

export interface BoardMoves {
  store: RowStore;
  active: View;
  result: Row[];
  groupField: Field | undefined;
  ask: Ask;
  t: T;
}

export function cardMove(
  arranged: Arranged,
  id: string,
  from: string,
  column: string,
  index: number,
): CardMove | null {
  const cards = arranged.grouped.get(column) ?? [];
  const within = from === column;

  if (within && cards.findIndex((row) => row.id === id) === index) return null;
  const rest = cards.filter((row) => row.id !== id);

  return {
    id,
    column,
    within,
    place: {
      before: rest[index]?.id ?? null,
      after: rest[index - 1]?.id ?? null,
    },
  };
}

function sortedByDefault(view: View) {
  return !view.sort && !view.descending && !view.thenSort?.length;
}

async function mayArrange(board: BoardMoves, move: CardMove) {
  const { active, t } = board;

  if (active.sort === MANUAL_ORDER || sortedByDefault(active)) return true;
  if (!move.within) return false;

  const confirmed = await board.ask(t("arrangeManuallyQuestion"), undefined, {
    detail: t("arrangeManuallyDetail"),
    action: t("arrangeManually"),
  });

  return !!confirmed;
}

function arrange(board: BoardMoves, move: CardMove) {
  const { db } = board.store;
  const shown = board.result.map((row) => row.id);
  const latest = views(db).get(board.active.id) ?? board.active;

  db.doc.transact(() => {
    if (latest.sort !== MANUAL_ORDER) {
      orderLike(db, shown);
      changeView(db, latest, {
        sort: MANUAL_ORDER,
        descending: false,
        thenSort: [],
      });
    }

    placeRow(db, move.id, move.place, shown);
  });
}

export async function moveCard(board: BoardMoves, move: CardMove) {
  const arranging = await mayArrange(board, move);

  if (!move.within && board.groupField) {
    const stored = await storeValue(
      board.store,
      move.id,
      board.groupField,
      move.column,
    );

    if (!stored) return;
  }

  if (arranging) arrange(board, move);
}
