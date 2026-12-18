import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import type { T } from "../locale/locale";
import { command } from "../platform/native";
import {
  NOT_INDEXING,
  checkedIndexing,
  indexingDetail,
  indexingText,
  sameIndexing,
} from "./indexing";

const POLL_MS = 2500;

function loadIndexing(space: string) {
  return command<unknown>("drive_indexing", { space }).then(
    checkedIndexing,
    () => NOT_INDEXING,
  );
}

export function useIndexing(space: string) {
  const [indexing, setIndexing] = useState(NOT_INDEXING);

  useEffect(() => {
    let live = true;
    const load = () =>
      loadIndexing(space).then((next) => {
        if (live) setIndexing((now) => (sameIndexing(now, next) ? now : next));
      });

    void load();
    const polling = setInterval(() => void load(), POLL_MS);

    return () => {
      live = false;
      clearInterval(polling);
    };
  }, [space]);

  return indexing;
}

export function IndexingPill({
  space,
  className,
  t,
}: {
  space: string;
  className: string;
  t: T;
}) {
  const indexing = useIndexing(space);
  const text = indexingText(indexing, t);

  if (!text) return null;

  return (
    <span className={className} title={indexingDetail(indexing, t)}>
      <LoaderCircle className="spin" aria-hidden="true" />
      {text}
    </span>
  );
}
