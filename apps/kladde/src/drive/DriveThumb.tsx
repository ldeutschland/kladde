import { useEffect, useState } from "react";
import { FILE_PART_BYTES } from "../files/attachments";
import { useThumbnail } from "../files/thumbnails";
import type { DriveItem } from "./drive";
import { iconOf } from "./driveIcons";
import { previewKind } from "./previewKinds";

const MAX_THUMBNAIL_BYTES = 8 * FILE_PART_BYTES;
const NEARBY = "200px";

function hasThumbnail(item: DriveItem) {
  const kind = previewKind(item);

  return (
    (kind === "image" || kind === "pdf") &&
    Boolean(item.revision) &&
    item.size <= MAX_THUMBNAIL_BYTES
  );
}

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
  const wanted = seen && hasThumbnail(item);
  const preview = useThumbnail(
    "drive_thumbnail",
    wanted ? { space, doc: item.id, file: item.revision ?? "" } : null,
  );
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
