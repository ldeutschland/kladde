import { useRef, useState, type ReactElement } from "react";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import {
  NO_ROOM,
  TOO_MANY_VERSIONS,
  addPickedVersion,
  addVersion,
  type DriveItem,
} from "./drive";
import type { Guard } from "./guard";
import { keepTransferring } from "./keepTransferring";
import { discardPicked, missedPicks, pickNative } from "./nativePicking";

export interface VersionUpload {
  busy: string;
  open: (item: DriveItem) => void;
  drop: (item: DriveItem, file: File) => void;
  input: ReactElement;
}

export function readableVersionError(error: unknown, t: T) {
  if (String(error).includes(NO_ROOM)) return Error(t("driveNoRoom"));

  return String(error).includes(TOO_MANY_VERSIONS)
    ? Error(t("driveTooManyVersions"))
    : error;
}

async function nativeVersion(drive: Notebook, item: DriveItem, t: T) {
  const { files, missed } = await pickNative("files");
  const [first, ...rest] = files;

  await discardPicked(rest.map((picked) => picked.token));
  if (!first && missed) throw missedPicks(missed, t);
  if (!first) return 0;
  await addPickedVersion(drive, item.id, first);

  return first.size;
}

export function useVersionUpload(
  drive: Notebook,
  t: T,
  guard: Guard,
  native: boolean,
): VersionUpload {
  const input = useRef<HTMLInputElement | null>(null);
  const target = useRef<DriveItem | null>(null);
  const [busy, setBusy] = useState("");
  const upload = (send: () => Promise<number>) =>
    guard(async () => {
      setBusy(t("driveVersionUploading"));

      try {
        keepTransferring(await send(), t("driveKeepTitle"));
      } catch (error) {
        throw readableVersionError(error, t);
      } finally {
        setBusy("");
      }
    });
  const drop = (item: DriveItem, file: File) =>
    upload(async () => {
      await addVersion(drive, item.id, file);

      return file.size;
    });

  return {
    busy,
    drop,
    open: (item) => {
      if (native) return upload(() => nativeVersion(drive, item, t));
      target.current = item;
      input.current?.click();
    },
    input: (
      <input
        ref={input}
        type="file"
        className="hidden"
        tabIndex={-1}
        aria-hidden="true"
        data-version-upload
        onChange={(e) => {
          const [file] = Array.from(e.currentTarget.files ?? []);

          if (file && target.current) drop(target.current, file);
          e.currentTarget.value = "";
        }}
      />
    ),
  };
}
