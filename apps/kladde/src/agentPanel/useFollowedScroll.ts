import { useRef, type WheelEvent } from "react";

const AT_END = 2;
const NEAR_END = 100;

export function useFollowedScroll() {
  const scroller = useRef<HTMLDivElement>(null),
    following = useRef(true),
    lastTop = useRef(0);

  function trackScroll() {
    const view = scroller.current;

    if (!view) return;
    const { scrollTop, scrollHeight, clientHeight } = view;
    const distance = scrollHeight - scrollTop - clientHeight;
    const movedUp = scrollTop < lastTop.current;
    const movedDown = scrollTop > lastTop.current;

    if (movedUp) following.current = distance < AT_END;
    if (movedDown && distance < NEAR_END) following.current = true;
    lastTop.current = scrollTop;
  }

  function stopFollowing() {
    following.current = false;
  }

  function stopWhenWheelingUp(event: WheelEvent) {
    if (event.deltaY < 0) stopFollowing();
  }

  function scrollToEnd() {
    const view = scroller.current;

    following.current = true;
    view?.scrollTo({ top: view.scrollHeight });
    lastTop.current = view?.scrollTop ?? 0;
  }

  function follow() {
    trackScroll();
    if (following.current) scrollToEnd();
  }

  const scrollHandlers = {
    onScroll: trackScroll,
    onWheel: stopWhenWheelingUp,
    onTouchMove: stopFollowing,
  };

  return { scroller, scrollHandlers, follow, scrollToEnd };
}
