import { useLayoutEffect, type RefObject } from "react";

const BAR = ":scope > .drivebar";
const TOP = "--drivetop";
const SCROLLED = "data-scrolled";

export function useStickyBar(viewRef: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const view = viewRef.current;
    const bar = view?.querySelector<HTMLElement>(BAR);

    if (!view || !bar) return;
    const measure = () => view.style.setProperty(TOP, bar.offsetHeight + "px");
    const scrolled = () => view.toggleAttribute(SCROLLED, view.scrollTop > 0);
    const observer = new ResizeObserver(measure);

    measure();
    scrolled();
    observer.observe(bar);
    view.addEventListener("scroll", scrolled, { passive: true });

    return () => {
      observer.disconnect();
      view.removeEventListener("scroll", scrolled);
    };
  }, [viewRef]);
}
