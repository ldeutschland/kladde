import { useEffect, useRef, useSyncExternalStore } from "react";
import { shownItems, type MenuEntry } from "../workspace/nativeMenus";

export interface DriveMenus {
  title: string;
  folder: boolean;
  add: MenuEntry[];
  more: MenuEntry[];
  tools: MenuEntry[];
  showAdd: () => void;
  showMore: () => void;
}

type MenuList = "add" | "more" | "tools";

const LISTS: MenuList[] = ["add", "more", "tools"];
const listeners = new Set<() => void>();
let current: DriveMenus | null = null;

function publish(next: DriveMenus | null) {
  current = next;
  listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
  listeners.add(listener);

  return () => {
    listeners.delete(listener);
  };
}

export function useDriveMenus() {
  return useSyncExternalStore(subscribe, () => current);
}

function shapeOf(menus: DriveMenus | null) {
  if (!menus) return "";

  return JSON.stringify([
    menus.title,
    menus.folder,
    ...LISTS.map((list) => shownItems(menus[list])),
  ]);
}

export function usePublishedMenus(menus: DriveMenus | null) {
  const latest = useRef(menus);
  const shape = shapeOf(menus);

  latest.current = menus;
  useEffect(() => {
    const shown = latest.current;

    if (!shown) return;
    const relay = (list: MenuList) =>
      shown[list].map((entry) => ({
        ...entry,
        run: () =>
          latest.current?.[list].find((item) => item.id === entry.id)?.run(),
      }));

    publish({
      title: shown.title,
      folder: shown.folder,
      add: relay("add"),
      more: relay("more"),
      tools: relay("tools"),
      showAdd: () => latest.current?.showAdd(),
      showMore: () => latest.current?.showMore(),
    });
  }, [shape]);
  useEffect(() => () => publish(null), []);
}
