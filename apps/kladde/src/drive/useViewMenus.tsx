import { useState } from "react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import { useAsk } from "../ui/dialog";
import type { MenuEntry } from "../workspace/nativeMenus";
import { createFolder } from "./drive";
import { useImport } from "./driveActions";
import type { Guard } from "./guard";
import { useNativeSources, type PickSource } from "./nativePicking";
import { DriveActionSheet } from "./PhoneDriveHead";
import { usePublishedMenus } from "./phoneMenus";
import { addEntries } from "./usePhoneDrive";
import { recordedCreation } from "./useDriveUndo";
import { PHOTO_TYPES, useUploadInto } from "./useUploadInto";

interface ViewMenus {
  drive: Notebook;
  mobile: boolean;
  title: string;
  more: MenuEntry[];
  t: T;
  guard: Guard;
}

type Sheet = "add" | "more" | null;

function useRootSources(drive: Notebook, t: T, guard: Guard) {
  const importing = useImport(drive, t, guard);
  const sources = useNativeSources();
  const nativePick = (source: PickSource) =>
    sources.includes(source)
      ? (target: string | null) => importing.native(source, target)
      : null;
  const upload = useUploadInto(importing.picked, nativePick("files"));
  const photos = useUploadInto(
    importing.picked,
    nativePick("photos"),
    PHOTO_TYPES,
  );
  const scan = nativePick("scan");

  return { importing, upload, photos, scan };
}

export function useViewMenus(options: ViewMenus) {
  const { drive, mobile, title, more, t, guard } = options;
  const [sheet, setSheet] = useState<Sheet>(null);
  const [ask, asking] = useAsk(t);
  const { importing, upload, photos, scan } = useRootSources(drive, t, guard);
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (!name?.trim()) return;
      await recordedCreation(drive, async () => {
        const made = createFolder(drive, name, null);

        await drive.flush();

        return made;
      });
    });
  const add = addEntries({
    t,
    newFolder,
    photos: () => photos.open(null),
    files: () => upload.open(null),
    scan: scan && (() => scan(null)),
  });

  usePublishedMenus(
    mobile
      ? {
          title,
          folder: false,
          add,
          more,
          tools: [],
          showAdd: () => setSheet("add"),
          showMore: () => setSheet(more.length ? "more" : null),
        }
      : null,
  );

  return {
    busy: importing.busy,
    nodes: (
      <>
        {upload.input}
        {photos.input}
        {asking}
        {sheet && (
          <DriveActionSheet
            title={sheet === "add" ? t("createNew") : title}
            entries={sheet === "add" ? add : more}
            close={() => setSheet(null)}
            t={t}
          />
        )}
      </>
    ),
  };
}
