import { useEffect, useRef, useState } from "react";
import { clippedText } from "../notebook/clippedText";
import { reducedMotion } from "../workspace/edgeSwipe";

const CHARACTERS_PER_SECOND = 120;
const CATCH_UP_SECONDS = 0.8;
const WHOLE_TEXT = Infinity;
const UNFINISHED_LINK = /\[[^\]\n]{0,300}(?:\](?:\([^)\n]{0,2048})?)?$/;

function advanced(length: number, goal: number, seconds: number) {
  const speed = Math.max(
    CHARACTERS_PER_SECOND,
    (goal - length) / CATCH_UP_SECONDS,
  );

  return Math.min(goal, length + speed * seconds);
}

function readableStart(text: string, length: number) {
  return clippedText(text, Math.floor(length)).replace(UNFINISHED_LINK, "");
}

export function useRevealedText(text: string, live: boolean, failed: boolean) {
  const [length, setLength] = useState(WHOLE_TEXT);
  const goal = useRef(0);
  const revealing = length < text.length;
  const writing = live || (revealing && !failed);

  goal.current = text.length;

  useEffect(() => {
    if (live && !reducedMotion())
      setLength((shown) => Math.min(shown, goal.current));
    else if (!revealing) setLength(WHOLE_TEXT);
  }, [live, revealing]);

  useEffect(() => {
    if (!revealing) return;
    let previous = performance.now();
    let frame = requestAnimationFrame(reveal);

    function reveal(now: number) {
      const seconds = Math.max(0, now - previous) / 1000;

      previous = now;
      setLength((shown) => advanced(shown, goal.current, seconds));
      frame = requestAnimationFrame(reveal);
    }

    return () => cancelAnimationFrame(frame);
  }, [revealing]);

  return {
    text: writing && !failed ? readableStart(text, length) : text,
    writing,
    showAll: () => setLength(WHOLE_TEXT),
  };
}
