import { useEffect, useState } from "react";
import { command } from "../platform/native";

export type Thumbnail = [pages: number, jpeg: string] | null;

export interface ThumbnailSource {
  space: string;
  doc: string;
  file: string;
  name?: string;
}

const CACHE_LIMIT = 200;
const MAX_LOADING = 3;
const BASE64 = /^[A-Za-z0-9+/]*={0,2}$/;
const cache = new Map<string, Promise<Thumbnail>>();
const waiting: (() => void)[] = [];
let loading = 0;

async function inTurn<V>(run: () => Promise<V>) {
  if (loading < MAX_LOADING) loading++;
  else await new Promise<void>((go) => waiting.push(go));

  try {
    return await run();
  } finally {
    const next = waiting.shift();

    if (next) next();
    else loading--;
  }
}

export function checkedThumbnail(value: unknown): Thumbnail {
  if (!Array.isArray(value) || value.length !== 2) return null;
  const [pages, jpeg] = value as unknown[];

  if (!Number.isSafeInteger(pages) || (pages as number) < 0) return null;
  if (typeof jpeg !== "string" || !jpeg || !BASE64.test(jpeg)) return null;

  return [pages as number, jpeg];
}

function remember(key: string, loaded: Promise<Thumbnail>) {
  cache.set(key, loaded);
  const oldest = cache.keys().next().value;

  if (cache.size > CACHE_LIMIT && oldest) cache.delete(oldest);
}

export function loadThumbnail(
  name: string,
  source: ThumbnailSource,
  forgetEmpty = false,
  changes = 0,
) {
  const key = [name, source.space, source.file, changes].join(":");
  const known = cache.get(key);

  if (known) return known;
  const loaded = inTurn(() => command<unknown>(name, { ...source })).then(
    (answer) => {
      const checked = checkedThumbnail(answer);

      if (!checked && forgetEmpty) cache.delete(key);

      return checked;
    },
    () => {
      cache.delete(key);

      return null;
    },
  );

  remember(key, loaded);

  return loaded;
}

export function useThumbnail(name: string, source: ThumbnailSource | null) {
  const [preview, setPreview] = useState<Thumbnail>(null);
  const { space = "", doc = "", file = "", name: title } = source ?? {};

  useEffect(() => {
    let current = true;
    const named = title === undefined ? {} : { name: title };

    setPreview(null);
    if (file)
      void loadThumbnail(name, { space, doc, file, ...named }).then(
        (loaded) => {
          if (current) setPreview(loaded);
        },
      );

    return () => {
      current = false;
    };
  }, [name, space, doc, file, title]);

  return preview;
}
