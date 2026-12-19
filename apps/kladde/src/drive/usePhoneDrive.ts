import { useState } from "react";
import type { T, Word } from "../locale/locale";
import type { MenuEntry } from "../workspace/nativeMenus";
import type { DriveItem } from "./drive";
import type { DriveActions } from "./driveActions";
import type { GroupKey, Layout, SortKey, ViewSettings } from "./driveLayout";
import { usePublishedMenus, type DriveMenus } from "./phoneMenus";

type Sheet = "add" | "more" | null;

interface PhoneDrive {
  mobile: boolean;
  title: string;
  folder: boolean;
  view: ViewSettings;
  changeView: (next: Partial<ViewSettings>) => void;
  newFolder: () => void;
  photos: () => void;
  files: () => void;
  scan: (() => void) | null;
  refresh: () => void;
  selecting: boolean;
  setSelecting: (on: boolean) => void;
  chosen: DriveItem[];
  actions: DriveActions;
  filtering: boolean;
  toggleFilters: () => void;
  t: T;
}

const LAYOUTS: [Layout, Word, string][] = [
  ["list", "list", "list.bullet"],
  ["grid", "driveGrid", "square.grid.2x2"],
];

const SORTS: [SortKey, Word, string][] = [
  ["name", "name", "textformat"],
  ["modified", "driveModified", "clock"],
  ["size", "driveSize", "chart.bar"],
  ["kind", "driveKind", "doc"],
];

const GROUPS: [GroupKey, Word, string][] = [
  ["none", "driveGroupNone", "list.bullet.rectangle"],
  ["kind", "driveGroupByKind", "square.stack"],
  ["date", "driveGroupByDate", "calendar"],
];

export interface AddSources {
  newFolder: () => void;
  photos: () => void;
  files: () => void;
  scan: (() => void) | null;
  t: T;
}

function scanEntry({ scan, t }: AddSources): MenuEntry[] {
  if (!scan) return [];

  return [
    {
      id: "scan",
      title: t("driveScan"),
      symbol: "doc.viewfinder",
      group: 0,
      run: scan,
    },
  ];
}

export function addEntries(phone: AddSources): MenuEntry[] {
  const { t } = phone;

  return [
    {
      id: "photos",
      title: t("drivePhotos"),
      symbol: "photo.on.rectangle",
      group: 0,
      run: phone.photos,
    },
    ...scanEntry(phone),
    {
      id: "files",
      title: t("driveFiles"),
      symbol: "doc.badge.plus",
      group: 0,
      run: phone.files,
    },
    {
      id: "newFolder",
      title: t("newFolder"),
      symbol: "folder.badge.plus",
      group: 1,
      run: phone.newFolder,
    },
  ];
}

function selectEntry(phone: PhoneDrive): MenuEntry {
  const { selecting, t } = phone;

  return {
    id: selecting ? "done" : "select",
    title: t(selecting ? "driveDone" : "driveSelect"),
    symbol: selecting ? "checkmark" : "checkmark.circle",
    group: 0,
    run: () => phone.setSelecting(!selecting),
  };
}

function toolEntries(phone: PhoneDrive): MenuEntry[] {
  const { chosen, actions, t } = phone;

  if (!phone.selecting) return [];
  const ids = chosen.map((item) => item.id);
  const none = ids.length === 0;
  const single = chosen.length === 1 && chosen[0].kind === "file";
  const offline: MenuEntry[] = actions.keepsAll
    ? []
    : [
        {
          id: "offline",
          title: t("driveKeepOffline"),
          symbol: "pin",
          group: 0,
          disabled: none,
          run: () => actions.keepOffline(ids, true),
        },
      ];

  return [
    {
      id: "share",
      title: t("driveShare"),
      symbol: "square.and.arrow.up",
      group: 0,
      disabled: !single,
      run: () => single && actions.download(chosen[0]),
    },
    {
      id: "copy",
      title: t("copy"),
      symbol: "doc.on.doc",
      group: 0,
      disabled: none,
      run: () => {
        actions.copy(ids);
        phone.setSelecting(false);
      },
    },
    {
      id: "move",
      title: t("move"),
      symbol: "folder",
      group: 0,
      disabled: none,
      run: () => actions.moveTo(ids),
    },
    ...offline,
    {
      id: "trash",
      title: t("toTrash"),
      symbol: "trash",
      group: 0,
      destructive: true,
      disabled: none,
      run: () => {
        actions.trash(ids);
        phone.setSelecting(false);
      },
    },
  ];
}

function moreEntries(phone: PhoneDrive): MenuEntry[] {
  const { view, changeView, t } = phone;
  const layouts = LAYOUTS.map(([layout, word, symbol]) => ({
    id: layout,
    title: t(word),
    symbol,
    group: 1,
    checked: view.layout === layout,
    run: () => changeView({ layout }),
  }));
  const sorts = SORTS.map(([sort, word, symbol]) => ({
    id: "sort" + sort[0].toUpperCase() + sort.slice(1),
    title: t(word),
    symbol,
    group: 2,
    checked: view.sort === sort,
    run: () =>
      changeView(
        view.sort === sort ? { descending: !view.descending } : { sort },
      ),
  }));

  return [
    selectEntry(phone),
    ...layouts,
    ...sorts,
    ...groupEntries(phone),
    ...gestureEntries(phone),
  ];
}

function groupEntries(phone: PhoneDrive): MenuEntry[] {
  const { view, changeView, t } = phone;
  const filters: MenuEntry = {
    id: phone.filtering ? "hideFilters" : "showFilters",
    title: t(phone.filtering ? "driveHideFilters" : "driveShowFilters"),
    symbol: "line.3.horizontal.decrease.circle",
    group: 3,
    checked: phone.filtering,
    run: phone.toggleFilters,
  };
  const groups = GROUPS.map(([group, word, symbol]) => ({
    id: "group" + group[0].toUpperCase() + group.slice(1),
    title: t(word),
    symbol,
    group: 3,
    checked: view.group === group,
    run: () => changeView({ group }),
  }));

  return [...groups, filters];
}

function gestureEntries(phone: PhoneDrive): MenuEntry[] {
  const { view, changeView, t } = phone;
  const refresh: MenuEntry = {
    id: "refresh",
    title: t("driveRefresh"),
    symbol: "arrow.clockwise",
    group: 2,
    run: phone.refresh,
  };

  if (view.layout !== "grid") return [refresh];

  return [
    {
      id: view.large ? "smallerTiles" : "largerTiles",
      title: t(view.large ? "driveSmallerTiles" : "driveLargerTiles"),
      symbol: view.large ? "minus.magnifyingglass" : "plus.magnifyingglass",
      group: 1,
      run: () => changeView({ large: !view.large }),
    },
    refresh,
  ];
}

export function usePhoneDrive(phone: PhoneDrive) {
  const [sheet, setSheet] = useState<Sheet>(null);
  const menus: DriveMenus = {
    title: phone.title,
    folder: phone.folder,
    add: addEntries(phone),
    more: moreEntries(phone),
    tools: toolEntries(phone),
    showAdd: () => setSheet("add"),
    showMore: () => setSheet("more"),
  };

  usePublishedMenus(phone.mobile ? menus : null);

  return { sheet, menus, close: () => setSheet(null) };
}
