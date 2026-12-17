import { useLayoutEffect, useRef, type RefObject } from "react";
import { reducedMotion } from "../workspace/edgeSwipe";

const SLIDING = ".column, .column > :not(header, .cardslot)";
const SLIDE_MS = 200;
const SLIDE_EASING = "cubic-bezier(0.2, 0.8, 0.2, 1)";

interface Place {
  left: number;
  top: number;
}

function slide(element: HTMLElement, from: Place, to: Place) {
  const left = from.left - to.left;
  const top = from.top - to.top;

  if ((!left && !top) || reducedMotion()) return;
  element.animate(
    [{ translate: `${left}px ${top}px` }, { translate: "0px 0px" }],
    { duration: SLIDE_MS, easing: SLIDE_EASING, composite: "add" },
  );
}

function follow(element: HTMLElement, places: WeakMap<HTMLElement, Place>) {
  if (element.dataset.lifted) return places.delete(element);
  const from = places.get(element);
  const to = { left: element.offsetLeft, top: element.offsetTop };

  places.set(element, to);
  if (from) slide(element, from, to);
}

export function useSlide(board: RefObject<HTMLElement | null>) {
  const places = useRef(new WeakMap<HTMLElement, Place>());

  useLayoutEffect(() => {
    board.current
      ?.querySelectorAll<HTMLElement>(SLIDING)
      .forEach((element) => follow(element, places.current));
  });
}
