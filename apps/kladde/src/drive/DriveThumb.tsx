import { useEffect, useState } from "react";
import { FILE_PART_BYTES } from "../files/attachments";
import { loadThumbnail, type Thumbnail } from "../files/thumbnails";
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

async function driveThumbnail(space: string, item: DriveItem) {
  const source = { space, doc: item.id, file: item.revision ?? "" };
  const found = await loadThumbnail("drive_thumbnail", source, FORGET_EMPTY);
  const looked = quickLookable(item) && item.size <= MAX_THUMBNAIL_BYTES;

  if (found || !looked) return found;

  return loadThumbnail(
    "drive_quick_look_thumbnail",
    { ...source, name: item.name },
    FORGET_EMPTY,
  );
}

function useDriveThumbnail(space: string, item: DriveItem, wanted: boolean) {
  const [preview, setPreview] = useState<Thumbnail>(null);
  const { id, revision, name, size, type, kind, parent, modified } = item;

  useEffect(() => {
    let current = true;
    const shown = { id, revision, name, size, type, kind, parent, modified };

    setPreview(null);
    if (wanted && kind === "file" && revision)
      void driveThumbnail(space, { ...shown, archived: null }).then(
        (found) => current && setPreview(found),
      );

    return () => {
      current = false;
    };
  }, [space, id, revision, name, size, type, kind, parent, modified, wanted]);

  return preview;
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
