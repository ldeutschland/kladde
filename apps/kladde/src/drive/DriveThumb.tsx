import { useEffect, useState } from "react";
import { FILE_PART_BYTES } from "../files/attachments";
import { loadThumbnail, type Thumbnail } from "../files/thumbnails";
import { useDocChanges } from "./docChanges";
import type { DriveItem } from "./drive";
import { iconOf } from "./driveIcons";
import { quickLookable } from "./previewKinds";

const MAX_THUMBNAIL_BYTES = 8 * FILE_PART_BYTES;
const NEARBY = "200px";
const FORGET_EMPTY = true;

function useSeen() {
  const [element, setElement] = useState<HTMLElement | null>(null);
  const [seen, setSeen] = useState(false);

  useEffect(() => {
    if (!element || seen) return;
    const observer = new IntersectionObserver(
      (entries) =>
        entries.some((entry) => entry.isIntersecting) && setSeen(true),
      { rootMargin: NEARBY },
    );

    observer.observe(element);

    return () => observer.disconnect();
  }, [element, seen]);

  return { ref: setElement, seen };
}

async function driveThumbnail(space: string, item: DriveItem, changes: number) {
  const source = { space, doc: item.id, file: item.revision ?? "" };
  const found = await loadThumbnail(
    "drive_thumbnail",
    source,
    FORGET_EMPTY,
    changes,
  );
  const looked = quickLookable(item) && item.size <= MAX_THUMBNAIL_BYTES;

  if (found || !looked) return found;

  return loadThumbnail(
    "drive_quick_look_thumbnail",
    { ...source, name: item.name },
    FORGET_EMPTY,
    changes,
  );
}

interface Shown {
  of: string;
  preview: Thumbnail;
}

function useDriveThumbnail(space: string, item: DriveItem, wanted: boolean) {
  const [shown, setShown] = useState<Shown>();
  const { id, revision, name, size, type, kind, parent, modified } = item;
  const changes = useDocChanges(id);
  const of = [space, id, revision].join(":");

  useEffect(() => {
    if (!wanted || kind !== "file" || !revision) return;
    let current = true;
    const file = { id, revision, name, size, type, kind, parent, modified };

    void driveThumbnail(space, { ...file, archived: null }, changes).then(
      (preview) => {
        if (current && preview) setShown({ of, preview });
      },
    );

    return () => {
      current = false;
    };
  }, [
    space,
    id,
    revision,
    name,
    size,
    type,
    kind,
    parent,
    modified,
    wanted,
    changes,
    of,
  ]);

  return shown?.of === of ? shown.preview : null;
}

export function DriveThumb({
  space,
  item,
  className,
}: {
  space: string;
  item: DriveItem;
  className: string;
}) {
  const { ref, seen } = useSeen();
  const preview = useDriveThumbnail(space, item, seen);
  const Icon = iconOf(item);

  return (
    <span className={className} ref={ref} aria-hidden="true">
      {preview ? (
        <img
          src={"data:image/jpeg;base64," + preview[1]}
          alt=""
          draggable={false}
        />
      ) : (
        <Icon />
      )}
    </span>
  );
}
