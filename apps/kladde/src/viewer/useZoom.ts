import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { Stage } from "./useStage";

const ZOOM_STEPS = [0.25, 0.5, 0.67, 0.8, 1, 1.25, 1.5, 2, 3, 4, 6];
const MIN_ZOOM = ZOOM_STEPS[0];
const MAX_ZOOM = ZOOM_STEPS[ZOOM_STEPS.length - 1];
const WHEEL_ZOOM = 0.01;
const CLOSER_ZOOM = 2;
const WHEEL_SETTLE_MS = 160;
const SHEET = ".sheet";

function clampZoom(zoom: number) {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

interface GestureEvent extends UIEvent {
  scale: number;
}

interface Anchor {
  held: Element;
  x: number;
  y: number;
  across: number;
  down: number;
}

interface Scaling {
  target: number;
  x?: number;
  y?: number;
  timer?: ReturnType<typeof setTimeout>;
}

function contentOf(stage: HTMLElement) {
  const content = stage.firstElementChild;

  return content instanceof HTMLElement ? content : null;
}

function anchorAt(stage: HTMLElement, x?: number, y?: number): Anchor | null {
  const box = stage.getBoundingClientRect();
  const atX = x ?? box.left + stage.clientWidth / 2;
  const atY = y ?? box.top + stage.clientHeight / 2;
  const sheet = document.elementFromPoint(atX, atY)?.closest(SHEET);
  const held = sheet && stage.contains(sheet) ? sheet : contentOf(stage);
  const own = held?.getBoundingClientRect();

  if (!held || !own?.width || !own.height) return null;

  return {
    held,
    x: atX,
    y: atY,
    across: (atX - own.left) / own.width,
    down: (atY - own.top) / own.height,
  };
}

function scrollBackTo(stage: HTMLElement, anchor: Anchor) {
  if (!anchor.held.isConnected) return;
  const own = anchor.held.getBoundingClientRect();

  stage.scrollLeft += own.left + anchor.across * own.width - anchor.x;
  stage.scrollTop += own.top + anchor.down * own.height - anchor.y;
}

function holdOrigin(stage: HTMLElement, x?: number, y?: number) {
  const content = contentOf(stage);

  if (!content) return;
  const box = stage.getBoundingClientRect();
  const own = content.getBoundingClientRect();
  const originX = (x ?? box.left + stage.clientWidth / 2) - own.left;
  const originY = (y ?? box.top + stage.clientHeight / 2) - own.top;

  content.style.transformOrigin = `${originX}px ${originY}px`;
  content.style.willChange = "transform";
}

function showScaled(stage: HTMLElement, ratio: number) {
  const content = contentOf(stage);

  if (content) content.style.transform = `scale(${ratio})`;
}

function unscale(stage: HTMLElement) {
  const content = contentOf(stage);

  if (!content) return;
  content.style.transform = "";
  content.style.transformOrigin = "";
  content.style.willChange = "";
}

export function useZoom(stage: Stage) {
  const [zoom, setZoom] = useState(1);
  const anchor = useRef<Anchor | null>(null);
  const scaling = useRef<Scaling | null>(null);
  const current = useRef(zoom);

  current.current = zoom;
  const zoomAround = useCallback(
    (next: number, x?: number, y?: number) => {
      const element = stage.ref.current;
      const target = clampZoom(next);

      if (!element || target === current.current) return;
      anchor.current = anchorAt(element, x, y);
      setZoom(target);
    },
    [stage.ref],
  );

  useLayoutEffect(() => {
    const element = stage.ref.current,
      held = anchor.current;

    anchor.current = null;
    if (element && !scaling.current) unscale(element);
    if (element && held) scrollBackTo(element, held);
  }, [zoom, stage.ref]);
  const { element } = stage;

  useEffect(() => {
    if (!element) return;
    let start = 1;
    const preview = (next: number, x?: number, y?: number) => {
      if (!scaling.current) {
        scaling.current = { target: current.current, x, y };
        holdOrigin(element, x, y);
      }

      scaling.current.target = clampZoom(next);
      showScaled(element, scaling.current.target / current.current);
    };
    const settle = () => {
      const held = scaling.current;

      scaling.current = null;
      if (!held) return;
      clearTimeout(held.timer);
      if (held.target === current.current) unscale(element);
      zoomAround(held.target, held.x, held.y);
    };
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const base = scaling.current?.target ?? current.current;

      preview(
        base * Math.exp(-event.deltaY * WHEEL_ZOOM),
        event.clientX,
        event.clientY,
      );
      if (!scaling.current) return;
      clearTimeout(scaling.current.timer);
      scaling.current.timer = setTimeout(settle, WHEEL_SETTLE_MS);
    };
    const begin = (event: Event) => {
      event.preventDefault();
      settle();
      start = current.current;
    };
    const pinch = (event: Event) => {
      event.preventDefault();
      preview(start * (event as GestureEvent).scale);
    };
    const end = (event: Event) => {
      event.preventDefault();
      settle();
    };

    element.addEventListener("wheel", wheel, { passive: false });
    element.addEventListener("gesturestart", begin);
    element.addEventListener("gesturechange", pinch);
    element.addEventListener("gestureend", end);

    return () => {
      settle();
      element.removeEventListener("wheel", wheel);
      element.removeEventListener("gesturestart", begin);
      element.removeEventListener("gesturechange", pinch);
      element.removeEventListener("gestureend", end);
    };
  }, [element, zoomAround]);

  return {
    zoom,
    zoomIn: () =>
      zoomAround(ZOOM_STEPS.find((step) => step > zoom + 0.001) ?? MAX_ZOOM),
    zoomOut: () =>
      zoomAround(
        [...ZOOM_STEPS].reverse().find((step) => step < zoom - 0.001) ??
          MIN_ZOOM,
      ),
    fit: () => zoomAround(1),
    toggle: (x: number, y: number) =>
      zoomAround(current.current === 1 ? CLOSER_ZOOM : 1, x, y),
  };
}

export type Zoom = ReturnType<typeof useZoom>;
