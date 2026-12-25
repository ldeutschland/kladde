import { useEffect, useRef, useState } from "react";

const PHONE = ".phone";
const FULL_SCREEN = ".palette, .peek, .versions";
const HANDLE_ZONE = 56;
const START_SLOP = 6;
const DISMISS_DISTANCE = 120;
const DISMISS_SPEED = 0.6;
const SETTLE_MS = 220;
const SETTLE = `translate ${SETTLE_MS}ms cubic-bezier(0.2, 0.8, 0.2, 1)`;
const BODY = ":scope > .panelbody";
const NO_DRAG = "input, textarea, select, [contenteditable='true'], .switch";

interface Drag {
  startY: number;
  lastY: number;
  lastTime: number;
  speed: number;
  active: boolean;
}

function scrolledAbove(target: Element | null, sheet: HTMLElement) {
  for (let node = target; node; node = node.parentElement) {
    if (node.scrollTop > 0) return true;
    if (node === sheet) return false;
  }

  return false;
}

function canDrag(e: TouchEvent, sheet: HTMLElement) {
  if (e.touches.length !== 1 || !document.querySelector(PHONE)) return false;
  if (sheet.matches(FULL_SCREEN)) return false;
  const target = e.target instanceof Element ? e.target : null;
  const fromTop = e.touches[0].clientY - sheet.getBoundingClientRect().top;

  if (target?.closest(NO_DRAG)) return false;

  return fromTop < HANDLE_ZONE || !scrolledAbove(target, sheet);
}

function place(sheet: HTMLElement, offset: number, animated: boolean) {
  sheet.style.transition = animated ? SETTLE : "none";
  sheet.style.translate = offset ? `0 ${offset}px` : "";
}

function putBack(sheet: HTMLElement) {
  place(sheet, 0, true);
  setTimeout(() => (sheet.style.transition = ""), SETTLE_MS);
}

function settle(sheet: HTMLElement, drag: Drag, close: () => void) {
  const offset = drag.lastY - drag.startY;
  const dismiss = offset > DISMISS_DISTANCE || drag.speed > DISMISS_SPEED;

  if (dismiss) {
    place(sheet, sheet.offsetHeight + offset, true);
    setTimeout(() => {
      close();
      setTimeout(() => sheet.isConnected && putBack(sheet), SETTLE_MS);
    }, SETTLE_MS);

    return;
  }

  putBack(sheet);
}

function follow(e: TouchEvent, sheet: HTMLElement, drag: Drag) {
  const y = e.touches[0].clientY;
  const offset = y - drag.startY;

  if (!drag.active && offset < START_SLOP) return offset >= 0;
  e.preventDefault();
  drag.active = true;
  drag.speed = (y - drag.lastY) / Math.max(1, e.timeStamp - drag.lastTime);
  drag.lastY = y;
  drag.lastTime = e.timeStamp;
  place(sheet, Math.max(0, offset), false);

  return true;
}

export function followSheetDrag(sheet: HTMLElement, close: () => void) {
  let drag: Drag | null = null;
  const start = (e: TouchEvent) => {
    const y = e.touches[0]?.clientY ?? 0;

    drag = canDrag(e, sheet)
      ? { startY: y, lastY: y, lastTime: e.timeStamp, speed: 0, active: false }
      : null;
  };
  const move = (e: TouchEvent) => {
    if (drag && !follow(e, sheet, drag)) drag = null;
  };
  const end = () => {
    if (drag?.active) settle(sheet, drag, close);
    drag = null;
  };

  sheet.addEventListener("touchstart", start, { passive: true });
  sheet.addEventListener("touchmove", move, { passive: false });
  sheet.addEventListener("touchend", end, { passive: true });
  sheet.addEventListener("touchcancel", end, { passive: true });

  return () => {
    if (drag?.active) putBack(sheet);
    sheet.removeEventListener("touchstart", start);
    sheet.removeEventListener("touchmove", move);
    sheet.removeEventListener("touchend", end);
    sheet.removeEventListener("touchcancel", end);
  };
}

function markTall(sheet: HTMLElement) {
  const scroller = sheet.querySelector<HTMLElement>(BODY) ?? sheet;

  if (scroller.scrollHeight > scroller.clientHeight + 1)
    sheet.setAttribute("data-tall", "");
}

export function followSheetHeight(sheet: HTMLElement) {
  const check = () => markTall(sheet);
  const sizes = new ResizeObserver(check);
  const changes = new MutationObserver(check);

  sizes.observe(sheet);
  changes.observe(sheet, { childList: true, subtree: true });
  check();

  return () => {
    sizes.disconnect();
    changes.disconnect();
  };
}

export function useSheet(close: () => void, draggable: boolean) {
  const [sheet, setSheet] = useState<HTMLElement | null>(null);
  const latest = useRef(close);

  latest.current = close;
  useEffect(() => {
    if (!sheet || !document.querySelector(PHONE)) return;
    const stopHeight = followSheetHeight(sheet);
    const stopDrag = draggable
      ? followSheetDrag(sheet, () => latest.current())
      : () => {};

    return () => {
      stopHeight();
      stopDrag();
    };
  }, [sheet, draggable]);

  return setSheet;
}
