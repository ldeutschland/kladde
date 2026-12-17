import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import type { FoundBox } from "./foundMarks";
import type { PdfInfo } from "./pdfPages";
import type { Stage } from "./useStage";

const FOCUS_LINE = 0.35;

function boxMiddle([, top, , height]: FoundBox) {
  return top + height / 2;
}

function pageAtLine(list: HTMLElement, line: number) {
  let low = 0,
    high = list.children.length - 1;

  while (low < high) {
    const middle = Math.ceil((low + high) / 2);

    if ((list.children[middle] as HTMLElement).offsetTop <= line) low = middle;
    else high = middle - 1;
  }

  return low;
}

export interface PagesInView {
  current: number;
  first: number;
  last: number;
}

const FIRST_PAGE: PagesInView = { current: 0, first: 0, last: 0 };

function pagesInView(element: HTMLElement, list: HTMLElement): PagesInView {
  const top = element.scrollTop - list.offsetTop;

  return {
    current: pageAtLine(list, top + element.clientHeight * FOCUS_LINE),
    first: pageAtLine(list, top),
    last: pageAtLine(list, top + element.clientHeight),
  };
}

function sameView(one: PagesInView, other: PagesInView) {
  return (
    one.current === other.current &&
    one.first === other.first &&
    one.last === other.last
  );
}

export function usePagesInView(
  element: HTMLElement | null,
  column: RefObject<HTMLElement | null>,
  count: number,
) {
  const [view, setView] = useState(FIRST_PAGE);

  useEffect(() => {
    if (!element) return;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const list = column.current;

      if (!list?.children.length) return;
      const seen = pagesInView(element, list);

      setView((known) => (sameView(known, seen) ? known : seen));
    };
    const scrolled = () => {
      frame ||= requestAnimationFrame(measure);
    };

    element.addEventListener("scroll", scrolled, { passive: true });
    measure();

    return () => {
      element.removeEventListener("scroll", scrolled);
      cancelAnimationFrame(frame);
    };
  }, [element, column, count]);

  return view;
}

interface ScrollOptions {
  stage: Stage;
  column: RefObject<HTMLElement | null>;
  padding: number;
  info: PdfInfo | null | undefined;
  stageWidth: number;
  startPage: number | undefined;
}

export function usePageJump(options: ScrollOptions) {
  const { stage, column, padding, info, stageWidth, startPage } = options;
  const opened = useRef(false);
  const go = useCallback(
    (index: number, box?: FoundBox) => {
      const element = stage.ref.current,
        list = column.current;
      const page = list?.children[index] as HTMLElement | undefined;

      if (!element || !list || !page) return;
      const top = list.offsetTop + page.offsetTop;

      element.scrollTop = box
        ? top + boxMiddle(box) * page.offsetHeight - element.clientHeight / 2
        : top - padding / 2;
    },
    [padding],
  );

  useLayoutEffect(() => {
    if (opened.current || !info || !stageWidth) return;
    opened.current = true;
    if (startPage) go(Math.min(startPage, info.sizes.length - 1));
  }, [info, stageWidth, startPage, go]);

  return go;
}
