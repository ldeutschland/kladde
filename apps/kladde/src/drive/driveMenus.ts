import {
  ClipboardPaste,
  Copy,
  CopyPlus,
  CornerLeftUp,
  Download,
  Eraser,
  Eye,
  EyeOff,
  FolderInput,
  FolderOpen,
  Pencil,
  Pin,
  PinOff,
  Trash2,
  Upload,
  FileUp,
  History,
  Link,
} from "lucide-react";
import type { T } from "../locale/locale";
import { showContextMenu, type MenuEntry } from "../ui/ContextMenu";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { previewKind, quickLookable } from "./previewKinds";

const MENU_GAP = 4;

export function showMenuBelow(target: HTMLElement, entries: MenuEntry[]) {
  const box = target.getBoundingClientRect();

  showContextMenu(
    {
      clientX: box.left,
      clientY: box.bottom + MENU_GAP,
      preventDefault: () => undefined,
    },
    entries,
  );
}

function openEntries(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  if (item.kind === "folder")
    return [
      { label: t("open"), icon: FolderOpen, run: () => actions.open(item) },
      {
        label: t("driveUploadHere"),
        icon: Upload,
        run: () => actions.uploadInto(item.id),
      },
      {
        label: t("driveExport"),
        icon: Download,
        run: () => actions.exportFolder(item),
      },
    ];
  const preview: MenuEntry[] =
    previewKind(item) || quickLookable(item)
      ? [{ label: t("preview"), icon: Eye, run: () => actions.open(item) }]
      : [];

  return [
    ...preview,
    {
      label: t("downloadFile"),
      icon: Download,
      run: () => actions.download(item),
    },
    {
      label: t("driveNewVersion"),
      icon: FileUp,
      run: () => actions.newVersion(item),
    },
    {
      label: t("driveVersionsMenu"),
      icon: History,
      run: () => actions.versions(item),
    },
  ];
}

function levelUpEntries(
  ids: string[],
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  const up = actions.levelUp(ids);

  if (!up) return [];

  return [
    {
      label: t("driveMoveUp").replace("{name}", () => up.name),
      icon: CornerLeftUp,
      run: () => actions.move(ids, up.target),
    },
  ];
}

function organizeEntries(
  ids: string[],
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  return [
    {
      label: t("duplicate"),
      icon: CopyPlus,
      hint: "⌘D",
      run: () => actions.duplicate(ids),
    },
    { label: t("copy"), icon: Copy, hint: "⌘C", run: () => actions.copy(ids) },
    {
      label: t("driveMoveTo"),
      icon: FolderInput,
      run: () => actions.moveTo(ids),
    },
    ...levelUpEntries(ids, actions, t),
  ];
}

function pasteEntries(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  if (item.kind !== "folder" || !actions.copied) return [];

  return [
    {
      label: t("paste"),
      icon: ClipboardPaste,
      run: () => actions.paste(item.id, false),
    },
  ];
}

function offlineEntries(
  ids: string[],
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  if (actions.keepsAll) return [];
  const state = ids.length === 1 ? actions.pinState(ids[0]) : null;
  const freeing: MenuEntry = {
    label: t("driveFreeUp"),
    icon: Eraser,
    run: () => actions.freeUp(ids),
  };

  if (state === "inherited")
    return [
      {
        label: t("driveOfflineInherited"),
        icon: Pin,
        disabled: true,
        run: () => undefined,
      },
    ];
  if (state === "direct")
    return [
      {
        label: t("driveStopOffline"),
        icon: PinOff,
        run: () => actions.keepOffline(ids, false),
      },
      freeing,
    ];

  return [
    {
      label: t("driveKeepOffline"),
      icon: Pin,
      run: () => actions.keepOffline(ids, true),
    },
    freeing,
  ];
}

export function itemMenu(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  const ai: MenuEntry = {
    label: t(item.aiExcluded ? "driveShowToAi" : "aiExclude"),
    icon: item.aiExcluded ? Eye : EyeOff,
    run: () => actions.excludeFromAi(item),
  };

  if (actions.fixed(item.id))
    return [
      ...openEntries(item, actions, t),
      "separator",
      ...pasteEntries(item, actions, t),
      ...offlineEntries([item.id], actions, t),
      ai,
    ];

  return [
    ...openEntries(item, actions, t),
    {
      label: t("driveCopyLink"),
      icon: Link,
      run: () => actions.copyLink(item),
    },
    { label: t("rename"), icon: Pencil, run: () => actions.rename(item) },
    "separator",
    ...organizeEntries([item.id], actions, t),
    ...pasteEntries(item, actions, t),
    ...offlineEntries([item.id], actions, t),
    ai,
    "separator",
    {
      label: t("toTrash"),
      icon: Trash2,
      danger: true,
      run: () => actions.trash([item.id]),
    },
  ];
}

export function bulkMenu(
  ids: string[],
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  return [
    ...organizeEntries(ids, actions, t),
    ...offlineEntries(ids, actions, t),
    "separator",
    {
      label: t("driveTrashSelected").replace("{count}", String(ids.length)),
      icon: Trash2,
      danger: true,
      run: () => actions.trash(ids),
    },
  ];
}
