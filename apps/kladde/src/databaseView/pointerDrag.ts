import type { PointerEvent } from "react";

const DRAG_DISTANCE = 5;
const TOUCH_HOLD_MS = 350;
const EDGE_ZONE = 48;
const EDGE_SPEED = 14;
const PAGE_SCROLLERS = ".document, .panel";

export interface Pointer {
  x: number;
  y: number;
  dx: number;
  dy: number;
}

export interface PointerFollow {
  begin: () => void;
  move: (pointer: Pointer) => void;
  release: () => void;
  finish: () => void;
}

interface Session {
  area: HTMLElement | null;
  follow: PointerFollow;
  origin: { x: number; y: number };
  touch: boolean;
  pointer: Pointer;
  active: boolean;
  frame: number;
  stop: () => void;
}

function edgeStep(position: number, start: number, end: number) {
  if (position < start + EDGE_ZONE) return -EDGE_SPEED;
  if (position > end - EDGE_ZONE) return EDGE_SPEED;

  return 0;
}

function scrolled(element: Element, left: number, top: number) {
  const before = [element.scrollLeft, element.scrollTop];

  element.scrollLeft += left;
  element.scrollTop += top;

  return element.scrollLeft !== before[0] || element.scrollTop !== before[1];
}

function verticalScroller(area: HTMLElement) {
  if (area.scrollHeight > area.clientHeight) return area;

  return area.closest(PAGE_SCROLLERS) ?? document.scrollingElement;
}

function scrollNearEdges(area: HTMLElement | null, pointer: Pointer) {
  if (!area) return false;
  const box = area.getBoundingClientRect();
  const sideways = scrolled(area, edgeStep(pointer.x, box.left, box.right), 0);
  const scroller = verticalScroller(area);

  if (!scroller) return sideways;
  const shown = scroller.getBoundingClientRect();
  const top = Math.max(shown.top, 0);
  const bottom = Math.min(shown.bottom, window.innerHeight);

  return scrolled(scroller, 0, edgeStep(pointer.y, top, bottom)) || sideways;
}

function keepScrolling(session: Session) {
  session.frame = requestAnimationFrame(() => {
    if (scrollNearEdges(session.area, session.pointer))
      session.follow.move(session.pointer);
    keepScrolling(session);
  });
}

function beginDrag(session: Session) {
  session.active = true;
  getSelection()?.removeAllRanges();
  session.follow.begin();
  session.follow.move(session.pointer);
  keepScrolling(session);
}

function pointerMoved(session: Session, ev: globalThis.PointerEvent) {
  const { origin } = session;

  session.pointer = {
    x: ev.clientX,
    y: ev.clientY,
    dx: ev.clientX - origin.x,
    dy: ev.clientY - origin.y,
  };

  if (session.active) return session.follow.move(session.pointer);
  if (Math.hypot(session.pointer.dx, session.pointer.dy) < DRAG_DISTANCE)
    return;
  if (session.touch) return session.stop();
  beginDrag(session);
}

function newSession(
  e: PointerEvent<HTMLElement>,
  area: HTMLElement | null,
  follow: PointerFollow,
): Session {
  const origin = { x: e.clientX, y: e.clientY };

  return {
    area,
    follow,
    origin,
    touch: e.pointerType !== "mouse",
    pointer: { ...origin, dx: 0, dy: 0 },
    active: false,
    frame: 0,
    stop: () => {},
  };
}

export function followPointer(
  e: PointerEvent<HTMLElement>,
  area: HTMLElement | null,
  follow: PointerFollow,
) {
  const session = newSession(e, area, follow);
  const hold = session.touch
    ? setTimeout(() => beginDrag(session), TOUCH_HOLD_MS)
    : undefined;
  const move = (ev: globalThis.PointerEvent) => pointerMoved(session, ev);
  const release = () => {
    if (session.active) follow.release();
    session.stop();
  };
  const holdPage = (ev: TouchEvent) => {
    if (session.active) ev.preventDefault();
  };

  session.stop = () => {
    clearTimeout(hold);
    cancelAnimationFrame(session.frame);
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", release);
    window.removeEventListener("pointercancel", session.stop);
    window.removeEventListener("touchmove", holdPage);
    follow.finish();
  };

  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", release);
  window.addEventListener("pointercancel", session.stop);
  window.addEventListener("touchmove", holdPage, { passive: false });

  return session.stop;
}
