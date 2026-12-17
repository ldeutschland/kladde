import { useEffect, useState, type RefObject } from "react";
import { useEditorState } from "@blocknote/react";
import type { BlockNoteEditor } from "@blocknote/core";
import type { T } from "../locale/locale";
import { findBlock, scrollParent } from "./selectionDom";

const DEEPEST_LEVEL = 3;
const FEWEST_HEADINGS = 2;
const READING_LINE = 96;
const JUMP_MARGIN = 24;
const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

interface Heading {
  id: string;
  level: number;
  text: string;
}

function headingsOf(editor: BlockNoteEditor) {
  const found: Heading[] = [];

  editor.prosemirrorState.doc.descendants((node, _position, parent) => {
    if (node.type.name !== "heading") return true;
    const id = String(parent?.attrs.id ?? "");
    const level = Number(node.attrs.level);
    const text = node.textContent.trim();

    if (id && text && level <= DEEPEST_LEVEL) found.push({ id, level, text });

    return false;
  });

  return found;
}

function sameHeadings(current: Heading[], previous: Heading[] | null) {
  return (
    !!previous &&
    current.length === previous.length &&
    current.every(
      (heading, index) =>
        heading.id === previous[index].id &&
        heading.level === previous[index].level &&
        heading.text === previous[index].text,
    )
  );
}

function reachedEnd(scroller: HTMLElement) {
  const rest = scroller.scrollHeight - scroller.clientHeight;

  return rest > 0 && scroller.scrollTop >= rest - 1;
}

function headingInView(
  root: HTMLElement,
  scroller: HTMLElement,
  headings: Heading[],
) {
  if (reachedEnd(scroller)) return headings.at(-1)?.id ?? "";
  const line = scroller.getBoundingClientRect().top + READING_LINE;
  let current = "";

  for (const heading of headings) {
    const element = findBlock(root, heading.id);

    if (element && element.getBoundingClientRect().top <= line)
      current = heading.id;
  }

  return current;
}

function useHeadingInView(
  section: RefObject<HTMLElement | null>,
  headings: Heading[],
) {
  const [current, setCurrent] = useState("");

  useEffect(() => {
    const root = section.current;
    const scroller = root && scrollParent(root);

    if (!root || !scroller) return;
    let frame = 0;
    const update = () => {
      frame = 0;
      setCurrent(headingInView(root, scroller, headings));
    };
    const schedule = () => {
      frame ||= requestAnimationFrame(update);
    };

    update();
    scroller.addEventListener("scroll", schedule, { passive: true });

    return () => {
      scroller.removeEventListener("scroll", schedule);
      cancelAnimationFrame(frame);
    };
  }, [section, headings]);

  return current;
}

function jumpTo(root: HTMLElement | null, id: string) {
  const element = root && findBlock(root, id);
  const scroller = root && scrollParent(root);

  if (!element || !scroller) return;
  const offset =
    element.getBoundingClientRect().top - scroller.getBoundingClientRect().top;

  scroller.scrollBy({
    top: offset - JUMP_MARGIN,
    behavior: matchMedia(REDUCED_MOTION).matches ? "auto" : "smooth",
  });
}

export function Outline({
  editor,
  section,
  t,
}: {
  editor: BlockNoteEditor;
  section: RefObject<HTMLElement | null>;
  t: T;
}) {
  const headings = useEditorState({
    editor,
    selector: ({ editor: current }) => headingsOf(current),
    equalityFn: sameHeadings,
  });
  const inView = useHeadingInView(section, headings);

  if (headings.length < FEWEST_HEADINGS) return null;

  return (
    <nav className="outline" aria-label={t("pageOutline")}>
      <ol>
        {headings.map((heading) => (
          <li key={heading.id} data-level={heading.level}>
            <button
              type="button"
              aria-label={heading.text}
              aria-current={heading.id === inView ? "location" : undefined}
              onClick={() => jumpTo(section.current, heading.id)}
            >
              <span className="outlinemark" aria-hidden="true" />
              <span className="outlinetext">{heading.text}</span>
            </button>
          </li>
        ))}
      </ol>
    </nav>
  );
}
