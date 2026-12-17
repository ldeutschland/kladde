export interface Selection {
  ids: string[];
  anchor: string | null;
}

export type ClickMode = "only" | "toggle" | "range";

export const NOTHING: Selection = { ids: [], anchor: null };

function toggled(selection: Selection, id: string): Selection {
  const ids = selection.ids.includes(id)
    ? selection.ids.filter((chosen) => chosen !== id)
    : [...selection.ids, id];

  return { ids, anchor: id };
}

function ranged(selection: Selection, order: string[], id: string): Selection {
  const from = order.indexOf(selection.anchor ?? id);
  const to = order.indexOf(id);

  if (from < 0 || to < 0) return { ids: [id], anchor: id };
  const [start, end] = from < to ? [from, to] : [to, from];

  return { ids: order.slice(start, end + 1), anchor: selection.anchor ?? id };
}

export function clicked(
  selection: Selection,
  order: string[],
  id: string,
  mode: ClickMode,
): Selection {
  if (mode === "toggle") return toggled(selection, id);
  if (mode === "range") return ranged(selection, order, id);

  return { ids: [id], anchor: id };
}

export function everything(order: string[]): Selection {
  return { ids: [...order], anchor: order[0] ?? null };
}

export function stillShown(selection: Selection, order: string[]): Selection {
  const ids = selection.ids.filter((id) => order.includes(id));

  if (ids.length === selection.ids.length) return selection;

  return {
    ids,
    anchor: ids.includes(selection.anchor ?? "") ? selection.anchor : null,
  };
}

export function clickMode(event: {
  metaKey: boolean;
  ctrlKey: boolean;
  shiftKey: boolean;
}): ClickMode {
  if (event.shiftKey) return "range";

  return event.metaKey || event.ctrlKey ? "toggle" : "only";
}
