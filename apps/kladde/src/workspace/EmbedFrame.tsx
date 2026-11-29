import {
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import type { T } from "../locale/locale";
import { recallOnDevice, rememberOnDevice } from "../platform/deviceMemory";

const HEIGHT_STORE = "kladde-embed-heights";
const MIN_HEIGHT = 120;
const MAX_HEIGHT = 1000;
const KEY_STEP = 40;
const KEY_STEPS = new Map([
  ["ArrowUp", -KEY_STEP],
  ["ArrowDown", KEY_STEP],
]);
const VIEW_FRAME =
  ":scope > .database > :is(.rowviewport, .board, .calendarview)";

interface Drag {
  top: number;
  start: number;
  next: number | null;
}

interface ResizerProps {
  height: number | null;
  shown: () => number | null;
  preview: (height: number) => void;
  keep: (height: number | null) => void;
  t: T;
}

function clampHeight(height: number) {
  return Math.round(Math.min(MAX_HEIGHT, Math.max(MIN_HEIGHT, height)));
}

function storedHeight(db: string) {
  const height = recallOnDevice(HEIGHT_STORE, db);

  return typeof height === "number" && Number.isFinite(height)
    ? clampHeight(height)
    : null;
}

function viewHeight(box: HTMLElement | null) {
  return box?.querySelector(VIEW_FRAME)?.getBoundingClientRect().height ?? null;
}

function heightStyle(height: number) {
  return { "--embed-height": height + "px" } as CSSProperties;
}

function useResizeDrag({ shown, preview, keep }: ResizerProps) {
  const drag = useRef<Drag | null>(null);
  const [dragging, setDragging] = useState(false);

  function start(e: PointerEvent<HTMLDivElement>) {
    const from = shown();

    if (e.button !== 0 || from === null) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { top: e.clientY, start: from, next: null };
    setDragging(true);
  }

  function move(e: PointerEvent<HTMLDivElement>) {
    if (!drag.current) return;
    const next = clampHeight(drag.current.start + e.clientY - drag.current.top);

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
  const { height, shown, keep, t } = props;
  const drag = useResizeDrag(props);

  function nudge(e: KeyboardEvent<HTMLDivElement>) {
    const step = KEY_STEPS.get(e.key);
    const from = shown();

    if (step === undefined || from === null) return;
    e.preventDefault();
    keep(clampHeight(from + step));
  }

  return (
    <div
      className="embedresize"
      role="separator"
      aria-orientation="horizontal"
      aria-label={t("resizeDatabase")}
      aria-valuemin={MIN_HEIGHT}
      aria-valuemax={MAX_HEIGHT}
      aria-valuenow={height ?? undefined}
      title={t("resizeDatabaseHint")}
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
  const [height, setHeight] = useState(() => storedHeight(db));
  const applied = resizable ? height : null;

  function keep(next: number | null) {
    setHeight(next);
    rememberOnDevice(HEIGHT_STORE, db, next);
  }

  return (
    <section
      ref={box}
      className="inlinedb"
      data-sized={applied !== null || undefined}
      style={applied === null ? undefined : heightStyle(applied)}
    >
      {children}
      {resizable && (
        <EmbedResizer
          height={height}
          shown={() => height ?? viewHeight(box.current)}
          preview={setHeight}
          keep={keep}
          t={t}
        />
      )}
    </section>
  );
}
