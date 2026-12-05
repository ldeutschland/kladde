import {
  ClipboardPaste,
  Copy,
  CopyPlus,
  Download,
  Eye,
  EyeOff,
  FolderInput,
  FolderOpen,
  Pencil,
  Trash2,
  Upload,
} from "lucide-react";
import type { T } from "../locale/locale";
import type { MenuEntry } from "../ui/ContextMenu";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import { previewKind, quickLookable } from "./previewKinds";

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

export function itemMenu(
  item: DriveItem,
  actions: DriveActions,
  t: T,
): MenuEntry[] {
  return [
    ...openEntries(item, actions, t),
    { label: t("rename"), icon: Pencil, run: () => actions.rename(item) },
    "separator",
    ...organizeEntries([item.id], actions, t),
    ...pasteEntries(item, actions, t),
    {
      label: t(item.aiExcluded ? "driveShowToAi" : "aiExclude"),
      icon: item.aiExcluded ? Eye : EyeOff,
      run: () => actions.excludeFromAi(item),
    },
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
    "separator",
    {
      label: t("driveTrashSelected").replace("{count}", String(ids.length)),
      icon: Trash2,
      danger: true,
      run: () => actions.trash(ids),
    },
  ];
}
