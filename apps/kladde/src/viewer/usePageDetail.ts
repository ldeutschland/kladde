import { useEffect, useRef, useState, type RefObject } from "react";
import { command } from "../platform/native";
import { invert, mapBox, sheetMatrix, type Box, type Turn } from "./marks";
import type { PdfSource } from "./pdfPages";

const SETTLE_MS = 150;
const GRID = 32;
const EDGE_STEP = 256;
const MAX_REGION_EDGE = 4096;
const JPEG_START = [0xff, 0xd8];

export interface Detail {
  href: string;
  box: Box;
}

interface DecodedPicture {
  href: string;
  image: HTMLImageElement;
}

export interface Placement {
  source: PdfSource;
  index: number;
  width: number;
  height: number;
  turn: Turn;
  scale: number;
}

function visibleBox(sheet: Element, stage: Element, scale: number) {
  const shown = sheet.getBoundingClientRect();
  const view = stage.getBoundingClientRect();
  const left = Math.max(shown.left, view.left);
  const top = Math.max(shown.top, view.top);
  const right = Math.min(shown.right, view.right);
  const bottom = Math.min(shown.bottom, view.bottom);

  if (right <= left || bottom <= top) return null;

  return {
    x: (left - shown.left) / scale,
    y: (top - shown.top) / scale,
    width: (right - left) / scale,
    height: (bottom - top) / scale,
  };
}

function snapped(start: number, end: number) {
  const from = Math.max(0, Math.floor(start * GRID) / GRID);
  const to = Math.min(1, Math.ceil(end * GRID) / GRID);

  return [from, to - from];
}

function regionOf(placement: Placement, shown: Box): Box {
  const { width, height, turn } = placement;
  const page = mapBox(invert(sheetMatrix(width, height, turn)), shown);
  const [x, w] = snapped(page.x / width, (page.x + page.width) / width);
  const [y, h] = snapped(page.y / height, (page.y + page.height) / height);

  return { x, y, width: w, height: h };
}

function regionEdge(placement: Placement, region: Box) {
  const { width, height, scale } = placement;
  const longest = Math.max(region.width * width, region.height * height);
  const pixels = longest * scale * (window.devicePixelRatio || 1);

  return Math.min(MAX_REGION_EDGE, Math.ceil(pixels / EDGE_STEP) * EDGE_STEP);
}

async function decodedPicture(href: string): Promise<DecodedPicture | null> {
  const image = new Image();

  image.src = href;

  try {
    await image.decode();
  } catch {
    URL.revokeObjectURL(href);

    return null;
  }

  return { href, image };
}

async function regionPicture(placement: Placement, region: Box, edge: number) {
  const body = await command<unknown>("page_region", {
    ...placement.source,
    area: {
      index: placement.index,
      region: [region.x, region.y, region.width, region.height],
      edge,
    },
  });

  if (!(body instanceof ArrayBuffer)) return null;
  const jpeg = new Uint8Array(body);

  if (jpeg[0] !== JPEG_START[0] || jpeg[1] !== JPEG_START[1]) return null;

  return decodedPicture(
    URL.createObjectURL(new Blob([jpeg], { type: "image/jpeg" })),
  );
}

function inPage(placement: Placement, region: Box): Box {
  const { width, height } = placement;

  return {
    x: region.x * width,
    y: region.y * height,
    width: region.width * width,
    height: region.height * height,
  };
}

export function usePageDetail(
  holder: RefObject<HTMLElement | null>,
  stage: RefObject<HTMLElement | null>,
  placement: Placement,
  wanted: boolean,
) {
  const [detail, setDetail] = useState<Detail | null>(null);
  const shown = useRef<DecodedPicture | null>(null);
  const latest = useRef(placement);
  const { source, index, width, height, turn, scale } = placement;

  latest.current = placement;

  useEffect(() => {
    const element = stage.current;

    if (!wanted || !element) return;
    let alive = true;
    let asked = "";
    let timer: ReturnType<typeof setTimeout> | undefined;
    const refresh = async () => {
      const now = latest.current;
      const sheet = holder.current?.querySelector(".sheet");
      const seen = sheet && visibleBox(sheet, element, now.scale);

      if (!seen) return;
      const region = regionOf(now, seen);
      const edge = regionEdge(now, region);
      const key = [
        region.x,
        region.y,
        region.width,
        region.height,
        edge,
      ].join();

      if (key === asked) return;
      asked = key;
      const picture = await regionPicture(now, region, edge).catch(() => null);

      if (!alive || asked !== key || !picture) {
        if (picture) URL.revokeObjectURL(picture.href);

        return;
      }

      if (shown.current) URL.revokeObjectURL(shown.current.href);
      shown.current = picture;
      setDetail({ href: picture.href, box: inPage(now, region) });
    };
    const later = () => {
      clearTimeout(timer);
      timer = setTimeout(() => void refresh(), SETTLE_MS);
    };

    later();
    element.addEventListener("scroll", later, { passive: true });

    return () => {
      alive = false;
      clearTimeout(timer);
      element.removeEventListener("scroll", later);
    };
  }, [wanted, scale, turn, width, height, source.file, index, holder, stage]);

  useEffect(() => {
    if (wanted) return;
    if (shown.current) URL.revokeObjectURL(shown.current.href);
    shown.current = null;
    setDetail(null);
  }, [wanted]);

  useEffect(
    () => () => {
      if (shown.current) URL.revokeObjectURL(shown.current.href);
    },
    [],
  );

  return wanted ? detail : null;
}
