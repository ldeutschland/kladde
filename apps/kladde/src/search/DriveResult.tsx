import { HardDrive } from "lucide-react";
import type { DriveItem } from "../drive/drive";
import type { DriveHit } from "../drive/searching";
import { DriveThumb } from "../drive/DriveThumb";
import type { T } from "../locale/locale";
import { Highlight } from "./Highlight";

export interface DriveEntry {
  item: DriveItem;
  place: string;
  hit?: DriveHit;
}

function detailOf(hit: DriveHit | undefined, query: string, t: T) {
  if (!hit) return null;
  if (hit.snippet) return <Highlight text={hit.snippet} query={query} />;
  if (hit.label && hit.matched)
    return t("driveRecognized").replace("{label}", hit.matched);

  return null;
}

export function DriveResult({
  space,
  found,
  query,
  t,
  open,
}: {
  space: string;
  found: DriveEntry;
  query: string;
  t: T;
  open: () => void;
}) {
  const detail = detailOf(found.hit, query, t);

  return (
    <button className="drive-result" onClick={open}>
      <DriveThumb space={space} item={found.item} className="filethumb" />
      <span className="grow searchhit">
        <span>
          <Highlight text={found.item.name} query={query} />
        </span>
        <small className="driveplace">
          <HardDrive aria-hidden="true" />
          {found.place}
          {detail && " · "}
          {detail}
        </small>
      </span>
    </button>
  );
}
