import {
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
  type RefObject,
} from "react";
import type { T } from "../locale/locale";
import { recallOnDevice, rememberOnDevice } from "../platform/deviceMemory";

const HEIGHT_STORE = "kladde-embed-heights";
const WIDTH_STORE = "kladde-embed-widths";
const MIN_HEIGHT = 120;
const MAX_HEIGHT = 1000;
const MIN_WIDTH = 320;
const MAX_WIDTH = 4000;
const PAGE_GUTTER = 32;
const KEY_STEP = 40;
const VIEW_FRAME =
  ":scope > .database > :is(.rowviewport, .board, .calendarview)";
const PAGE_FRAME = ".document";

const AXES = {
  x: {
    keys: new Map([
      ["ArrowLeft", -KEY_STEP],
      ["ArrowRight", KEY_STEP],
    ]),
    orientation: "vertical",
    className: "embedresize embedwidth",
    label: "resizeDatabaseWidth",
    hint: "resizeDatabaseWidthHint",
    at: (e: PointerEvent) => e.clientX,
  },
  y: {
    keys: new Map([
      ["ArrowUp", -KEY_STEP],
      ["ArrowDown", KEY_STEP],
    ]),
    orientation: "horizontal",
    className: "embedresize",
    label: "resizeDatabase",
    hint: "resizeDatabaseHint",
    at: (e: PointerEvent) => e.clientY,
  },
} as const;

interface Drag {
  origin: number;
  start: number;
  next: number | null;
}

interface ResizerProps {
  axis: keyof typeof AXES;
  size: number | null;
  min: number;
  max: number;
  shown: () => number | null;
  fit: (from: number, delta: number) => number;
  preview: (size: number) => void;
  keep: (size: number | null) => void;
  t: T;
}

function clamp(size: number, min: number, max: number) {
  return Math.round(Math.min(max, Math.max(min, size)));
}

function storedSize(store: string, db: string, min: number, max: number) {
  const size = recallOnDevice(store, db);

  return typeof size === "number" && Number.isFinite(size)
    ? clamp(size, min, max)
    : null;
}

function viewHeight(box: HTMLElement | null) {
  return box?.querySelector(VIEW_FRAME)?.getBoundingClientRect().height ?? null;
}

function frameWidth(box: HTMLElement | null) {
  return box?.getBoundingClientRect().width ?? null;
}

function pageRoom(box: HTMLElement | null) {
  const page = box?.closest(PAGE_FRAME);

  return page ? page.clientWidth - 2 * PAGE_GUTTER : null;
}

function columnWidth(box: HTMLElement | null) {
  const column = box?.parentElement;

  if (!column) return null;
  const style = getComputedStyle(column);

  return (
    column.clientWidth -
    parseFloat(style.paddingLeft) -
    parseFloat(style.paddingRight)
  );
}

function edgeOf(width: number, column: number) {
  return width <= column ? width : (width + column) / 2;
}

function widthAt(edge: number, column: number) {
  return edge <= column ? edge : 2 * edge - column;
}

function fitHeight(from: number, delta: number) {
  return clamp(from + delta, MIN_HEIGHT, MAX_HEIGHT);
}

function fitWidth(box: HTMLElement | null, from: number, delta: number) {
  const column = columnWidth(box);
  const room = pageRoom(box);

  if (column === null || room === null) return from;

  return clamp(widthAt(edgeOf(from, column) + delta, column), MIN_WIDTH, room);
}

function narrowest(width: number | null, room: number | null) {
  return width === null || room === null ? null : Math.min(width, room);
}

function pixels(size: number | null) {
  return size === null ? undefined : size + "px";
}

function sizeStyle(height: number | null, width: number | null) {
  return {
    "--embed-height": pixels(height),
    "--embed-width": pixels(width),
  } as CSSProperties;
}

function useStoredSize(store: string, db: string, min: number, max: number) {
  const [size, setSize] = useState(() => storedSize(store, db, min, max));

  function keep(next: number | null) {
    setSize(next);
    rememberOnDevice(store, db, next);
  }

  return { size, preview: setSize, keep };
}

function usePageRoom(box: RefObject<HTMLElement | null>, active: boolean) {
  const [room, setRoom] = useState<number | null>(null);

  useLayoutEffect(() => {
    const page = box.current?.closest(PAGE_FRAME);

    if (!active || !page) return;
    const measure = () => setRoom(pageRoom(box.current));
    const observer = new ResizeObserver(measure);

    measure();
    observer.observe(page);

    return () => observer.disconnect();
  }, [box, active]);

  return room;
}

function useResizeDrag({ axis, shown, fit, preview, keep }: ResizerProps) {
  const drag = useRef<Drag | null>(null);
  const [dragging, setDragging] = useState(false);

  function start(e: PointerEvent<HTMLDivElement>) {
    const from = shown();

    if (e.button !== 0 || from === null) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { origin: AXES[axis].at(e), start: from, next: null };
    setDragging(true);
  }

  function move(e: PointerEvent<HTMLDivElement>) {
    if (!drag.current) return;
    const next = fit(
      drag.current.start,
      AXES[axis].at(e) - drag.current.origin,
    );

    drag.current.next = next;
    preview(next);
  }

  function finish() {
    const next = drag.current?.next ?? null;

    drag.current = null;
    setDragging(false);
    if (next !== null) keep(next);
  }

  return { dragging, start, move, finish };
}

function EmbedResizer(props: ResizerProps) {
  const { axis, size, min, max, shown, fit, keep, t } = props;
  const setup = AXES[axis];
  const drag = useResizeDrag(props);

  function nudge(e: KeyboardEvent<HTMLDivElement>) {
    const step = setup.keys.get(e.key);
    const from = shown();

    if (step === undefined || from === null) return;
    e.preventDefault();
    keep(fit(from, step));
  }

  return (
    <div
      className={setup.className}
      role="separator"
      aria-orientation={setup.orientation}
      aria-label={t(setup.label)}
      aria-valuemin={min}
      aria-valuemax={max}
      aria-valuenow={size ?? undefined}
      title={t(setup.hint)}
      tabIndex={0}
      data-dragging={drag.dragging || undefined}
      onPointerDown={drag.start}
      onPointerMove={drag.move}
      onPointerUp={drag.finish}
      onPointerCancel={drag.finish}
      onDoubleClick={() => keep(null)}
      onKeyDown={nudge}
    />
  );
}

export function EmbedFrame({
  db,
  resizable,
  t,
  children,
}: {
  db: string;
  resizable: boolean;
  t: T;
  children: ReactNode;
}) {
  const box = useRef<HTMLElement>(null);
  const height = useStoredSize(HEIGHT_STORE, db, MIN_HEIGHT, MAX_HEIGHT);
  const width = useStoredSize(WIDTH_STORE, db, MIN_WIDTH, MAX_WIDTH);
  const room = usePageRoom(box, resizable);
  const shownHeight = resizable ? height.size : null;
  const shownWidth = resizable ? narrowest(width.size, room) : null;

  return (
    <section
      ref={box}
      className="inlinedb"
      data-sized={shownHeight !== null || undefined}
      data-width={shownWidth !== null || undefined}
      style={sizeStyle(shownHeight, shownWidth)}
    >
      {children}
      {resizable && (
        <EmbedResizer
          axis="y"
          {...height}
          min={MIN_HEIGHT}
          max={MAX_HEIGHT}
          shown={() => height.size ?? viewHeight(box.current)}
          fit={fitHeight}
          t={t}
        />
      )}
      {resizable && room !== null && (
        <EmbedResizer
          axis="x"
          {...width}
          size={shownWidth}
          min={MIN_WIDTH}
          max={room}
          shown={() => frameWidth(box.current)}
          fit={(from, delta) => fitWidth(box.current, from, delta)}
          t={t}
        />
      )}
    </section>
  );
}
