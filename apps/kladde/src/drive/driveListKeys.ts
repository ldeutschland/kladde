import type { KeyboardEvent } from "react";
import { jumpTarget, stepped } from "./driveLayout";
import type { ListProps } from "./DriveList";
import { NOTHING, clicked, everything } from "./driveSelection";
import { scrollToEntry, type Windowing } from "./useWindowing";

const TYPE_PAUSE_MS = 800;

export interface Typed {
  text: string;
  at: number;
}

export interface KeyPlace {
  list: HTMLElement;
  entries: HTMLElement;
  windowing: Windowing;
  typed: Typed;
  order: string[];
}

function entriesIn(list: HTMLElement) {
  return [...list.querySelectorAll<HTMLElement>("[data-id]")];
}

function shownEntry(list: HTMLElement, id: string) {
  return entriesIn(list).find((entry) => entry.dataset.id === id);
}

function columnsOf(place: KeyPlace) {
  if (place.windowing) return place.windowing.columns;
  const entries = entriesIn(place.list);
  const top = entries[0]?.offsetTop;
  const wrapped = entries.findIndex((entry) => entry.offsetTop !== top);

  return wrapped < 0 ? entries.length : wrapped;
}

function focusedId(list: HTMLElement) {
  const active = document.activeElement;

  return active instanceof HTMLElement && list.contains(active)
    ? (active.dataset.id ?? null)
    : null;
}

function reveal(place: KeyPlace, id: string) {
  const shown = shownEntry(place.list, id);

  if (shown) return shown.focus();
  scrollToEntry(place.entries, place.windowing, place.order.indexOf(id));
  requestAnimationFrame(() =>
    requestAnimationFrame(() => shownEntry(place.list, id)?.focus()),
  );
}

function moveFocus(
  e: KeyboardEvent<HTMLElement>,
  place: KeyPlace,
  props: ListProps,
) {
  const { order } = place;
  const from = order.indexOf(
    focusedId(place.list) ?? props.selection.anchor ?? "",
  );
  const next = stepped(
    from,
    e.key,
    props.layout,
    columnsOf(place),
    order.length,
  );

  if (next === null) return false;
  const id = order[next];

  props.select(
    clicked(props.selection, order, id, e.shiftKey ? "range" : "only"),
  );
  reveal(place, id);

  return true;
}

function typedJump(
  e: KeyboardEvent<HTMLElement>,
  place: KeyPlace,
  props: ListProps,
) {
  const { typed } = place;
  const now = Date.now();
  const fresh = now - typed.at > TYPE_PAUSE_MS;

  if (e.key.length !== 1 || e.altKey || (fresh && e.key === " ")) return false;
  typed.text = (fresh ? "" : typed.text) + e.key;
  typed.at = now;
  const names = props.items.map((item) => item.name);
  const index = jumpTarget(names, typed.text, props.lang);

  if (index < 0) return true;
  const id = place.order[index];

  props.select(clicked(props.selection, place.order, id, "only"));
  reveal(place, id);

  return true;
}

export function commandKey(
  e: KeyboardEvent<HTMLElement>,
  place: KeyPlace,
  props: ListProps,
) {
  const { selection, select, actions, layout } = props;
  const key = e.key.toLowerCase();
  const focused = props.items.find((item) => item.id === focusedId(place.list));

  if (key === "a") select(everything(place.order));
  else if (key === "backspace" && selection.ids.length)
    actions.trash(selection.ids);
  else if (key === "arrowdown" && focused) actions.open(focused);
  else if ((key === "=" || key === "+") && layout === "grid")
    props.resize(true);
  else if (key === "-" && layout === "grid") props.resize(false);
  else return false;

  return true;
}

export function plainKey(
  e: KeyboardEvent<HTMLElement>,
  place: KeyPlace,
  props: ListProps,
) {
  if (e.key === "Escape") {
    props.select(NOTHING);

    return true;
  }

  return moveFocus(e, place, props) || typedJump(e, place, props);
}
