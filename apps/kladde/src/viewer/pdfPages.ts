import { useEffect, useState, type RefObject } from "react";
import { command } from "../platform/native";
import type { Point } from "./marks";

export interface PdfSource {
  space: string;
  doc: string;
  file: string;
}

export interface PdfInfo {
  sizes: Point[];
  editable: boolean;
}

type Preview = [pages: number, jpeg: string] | null;
type Picture = string | null;

const CACHE_LIMIT = 24;
const PARALLEL = 2;
const SETTLE_MS = 120;
const NEAR_MARGIN = "150% 0px";
const MAX_SIDE = 100_000;
const EDGE_STEP = 256;
const MIN_EDGE = 512;
const MAX_EDGE = 2400;
const JPEG = /^[A-Za-z0-9+/]+=*$/;
const JPEG_START = [0xff, 0xd8];
const SKIPPED = Symbol("skipped");
const pictures = new Map<string, Promise<Picture>>();
const settled = new Map<string, string>();
const made = new Set<string>();
const wanted = new Map<string, number>();
const waiting: (() => void)[] = [];
let running = 0;

async function slot<T>(work: () => Promise<T>, still: () => boolean) {
  while (running >= PARALLEL) await new Promise<void>((go) => waiting.push(go));

  if (!still()) {
    waiting.pop()?.();

    return SKIPPED;
  }

  running++;

  try {
    return await work();
  } finally {
    running--;
    waiting.pop()?.();
  }
}

function pictureOf(preview: Preview) {
  if (!Array.isArray(preview) || typeof preview[1] !== "string") return null;
  if (!JPEG.test(preview[1])) return null;

  return "data:image/jpeg;base64," + preview[1];
}

function blobOf(body: unknown) {
  if (!(body instanceof ArrayBuffer)) return null;
  const jpeg = new Uint8Array(body);

  if (jpeg[0] !== JPEG_START[0] || jpeg[1] !== JPEG_START[1]) return null;
  const url = URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" }));

  made.add(url);

  return url;
}

function release(url: string) {
  if (!made.delete(url)) return;
  URL.revokeObjectURL(url);
}

function remember(key: string, loading: Promise<Picture>) {
  pictures.set(key, loading);
  const oldest = pictures.keys().next().value;

  if (pictures.size > CACHE_LIMIT && oldest !== undefined) {
    const url = settled.get(oldest);

    pictures.delete(oldest);
    settled.delete(oldest);
    if (url) release(url);
  }

  return loading;
}

function kept(key: string, loading: Promise<Picture>, found: Picture) {
  if (found && pictures.get(key) === loading) settled.set(key, found);

  return found;
}

function recalled(key: string) {
  const known = pictures.get(key);

  if (!known) return null;
  pictures.delete(key);
  pictures.set(key, known);

  return known;
}

function forgotten(key: string, loading: Promise<Picture>) {
  if (pictures.get(key) === loading) pictures.delete(key);

  return null;
}

function want(key: string, change: 1 | -1) {
  const count = (wanted.get(key) ?? 0) + change;

  if (count > 0) wanted.set(key, count);
  else wanted.delete(key);
}

async function loaded(
  source: PdfSource,
  index: number,
  thumb: boolean,
  edge: number,
) {
  if (thumb)
    return pictureOf(
      await command<Preview>("attachment_thumbnail", { ...source, index }),
    );

  return blobOf(
    await command<unknown>("page_picture", { ...source, index, edge }),
  );
}

function pictureKey(
  source: PdfSource,
  index: number,
  thumb: boolean,
  edge: number,
) {
  return [source.space, source.file, index, thumb, edge].join(":");
}

function picture(
  source: PdfSource,
  index: number,
  thumb: boolean,
  edge: number,
) {
  const key = pictureKey(source, index, thumb, edge);
  const known = recalled(key);

  if (known) return known;
  const loading: Promise<Picture> = slot(
    () => loaded(source, index, thumb, edge),
    () => wanted.has(key),
  ).then(
    (found) =>
      found === SKIPPED ? forgotten(key, loading) : kept(key, loading, found),
    () => forgotten(key, loading),
  );

  return remember(key, loading);
}

export function exceedsPicture(pixels: number) {
  return Number.isFinite(pixels) && pixels > MAX_EDGE;
}

export function pictureEdge(pixels: number) {
  if (!Number.isFinite(pixels)) return MAX_EDGE;
  const stepped = Math.ceil(pixels / EDGE_STEP) * EDGE_STEP;

  return Math.min(MAX_EDGE, Math.max(MIN_EDGE, stepped));
}

export function forgetPagePictures() {
  for (const url of [...made]) release(url);
  pictures.clear();
  settled.clear();
}

export function usePagePicture(
  source: PdfSource,
  index: number,
  near: boolean,
  thumb = false,
  edge = MAX_EDGE,
) {
  const [shown, setShown] = useState<Picture>(null);
  const { space, doc, file } = source;

  useEffect(() => {
    if (!near) {
      setShown(null);

      return;
    }

    const key = pictureKey({ space, doc, file }, index, thumb, edge);
    let current = true;
    let counted = false;
    const settle = setTimeout(() => {
      counted = true;
      want(key, 1);
      void picture({ space, doc, file }, index, thumb, edge).then((found) => {
        if (current) setShown((before) => found ?? before);
      });
    }, SETTLE_MS);

    return () => {
      current = false;
      clearTimeout(settle);
      if (counted) want(key, -1);
    };
  }, [space, doc, file, index, near, thumb, edge]);

  return shown;
}

export function useNear(
  element: RefObject<Element | null>,
  root: RefObject<Element | null>,
) {
  const [near, setNear] = useState(false);

  useEffect(() => {
    const target = element.current;

    if (!target) return;
    const observer = new IntersectionObserver(
      ([entry]) => setNear(entry.isIntersecting),
      { root: root.current, rootMargin: NEAR_MARGIN },
    );

    observer.observe(target);

    return () => observer.disconnect();
  }, [element, root]);

  return near;
}

function isSide(value: unknown): value is number {
  return (
    typeof value === "number" &&
    Number.isFinite(value) &&
    value > 0 &&
    value <= MAX_SIDE
  );
}

export async function pdfInfo(source: PdfSource): Promise<PdfInfo> {
  const info = await command<{ sizes?: unknown; editable?: unknown }>(
    "pdf_pages",
    { ...source },
  );
  const sizes = Array.isArray(info?.sizes) ? info.sizes : [];
  const valid = sizes.every(
    (size) =>
      Array.isArray(size) &&
      size.length === 2 &&
      isSide(size[0]) &&
      isSide(size[1]),
  );

  if (!sizes.length || !valid) throw Error("Invalid PDF");

  return { sizes: sizes as Point[], editable: info.editable === true };
}
