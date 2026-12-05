import {
  File,
  FileArchive,
  FileImage,
  FileSpreadsheet,
  FileText,
  Presentation,
  type LucideIcon,
} from "lucide-react";
import { Highlight } from "./Highlight";
import { useThumbnail, type Thumbnail } from "../files/thumbnails";
import type { SearchHit } from "./search";
import type { T } from "../locale/locale";

const ICONS: [RegExp, LucideIcon][] = [
  [/\.(png|jpe?g|gif|webp|avif|heic|heif|tiff?|bmp|svg)$/i, FileImage],
  [/\.(xlsx?|csv|tsv|numbers|ods)$/i, FileSpreadsheet],
  [/\.(pptx?|key|odp)$/i, Presentation],
  [/\.(zip|tar|gz|7z|rar)$/i, FileArchive],
  [/\.(pdf|docx?|txt|md|rtf|pages|odt)$/i, FileText],
];

function fileType(name: string) {
  return /\.([a-z0-9]{1,5})$/i.exec(name)?.[1].toUpperCase() ?? "";
}

function FileThumb({ preview, name }: { preview: Thumbnail; name: string }) {
  if (preview)
    return (
      <span className="filethumb" aria-hidden="true">
        <img
          src={"data:image/jpeg;base64," + preview[1]}
          alt=""
          draggable={false}
        />
      </span>
    );
  const Icon = ICONS.find(([pattern]) => pattern.test(name))?.[1] ?? File;

  return (
    <span className="filethumb" aria-hidden="true">
      <Icon />
      <small>{fileType(name)}</small>
    </span>
  );
}

function placeOf(hit: SearchHit, preview: Thumbnail, t: T) {
  const pages = preview?.[0] ?? 0;

  if (hit.snippet && (hit.page || pages > 1))
    return t("filePageNumber").replace("{page}", String((hit.page ?? 0) + 1));
  if (!hit.snippet && pages > 1)
    return t("filePageCount").replace("{count}", String(pages));

  return "";
}

export function FileResult({
  space,
  hit,
  query,
  t,
  open,
}: {
  space: string;
  hit: SearchHit;
  query: string;
  t: T;
  open: () => void;
}) {
  const preview = useThumbnail("attachment_thumbnail", {
    space,
    doc: hit.doc,
    file: hit.file ?? "",
  });
  const name = hit.name || t("file");
  const place = placeOf(hit, preview, t);
  const snippet = hit.snippet.replace(/\s+/g, " ").trim();

  return (
    <button className="file-result" onClick={open}>
      <FileThumb preview={preview} name={name} />
      <span className="grow searchhit">
        <span>
          <Highlight text={name} query={query} />
        </span>
        {(place || snippet) && (
          <small>
            {place}
            {place && snippet && " · "}
            <Highlight text={snippet} query={query} />
          </small>
        )}
      </span>
    </button>
  );
}
