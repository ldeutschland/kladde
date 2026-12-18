import { useEffect } from "react";
import { closeTab, cycleTab, type TabSet } from "./tabs";

const SHORTCUT_KEYS = ["f", "n", "[", "]", "\\", "j", "l"];
const DRIVE_KEY = "d";
const THEME_KEY = "l";
const OPEN_DIALOG = "[role='dialog']";
const APPLE = /Mac|iPhone|iPad|iPod/.test(navigator.platform);

export interface Shortcuts {
  tabs: TabSet | null;
  switchTo: (next: TabSet | null) => void;
  newTab: () => void;
  drive: () => void;
  run: (key: string) => void;
  toggle: (key: string) => boolean;
}

export function commandHeld(e: KeyboardEvent) {
  return e.metaKey || (!APPLE && e.ctrlKey);
}

function dialogOpen() {
  return !!document.querySelector(OPEN_DIALOG);
}

function driveShortcut(e: KeyboardEvent, key: string, shortcuts: Shortcuts) {
  if (key !== DRIVE_KEY || !commandHeld(e) || !e.shiftKey || e.altKey)
    return false;
  if (!shortcuts.tabs) return false;
  shortcuts.drive();

  return true;
}

function tabShortcut(e: KeyboardEvent, key: string, shortcuts: Shortcuts) {
  const { tabs, switchTo } = shortcuts;

  if (!tabs) return false;

  if (key === "tab" && e.ctrlKey) {
    switchTo(cycleTab(tabs, e.shiftKey ? -1 : 1));

    return true;
  }

  if (!commandHeld(e) || e.shiftKey || e.altKey) return false;

  if (key === "t") {
    shortcuts.newTab();

    return true;
  }

  if (key !== "w" || tabs.list.length < 2) return false;
  switchTo(closeTab(tabs, tabs.active));

  return true;
}

function plainShortcut(e: KeyboardEvent, key: string) {
  if (!commandHeld(e) || !SHORTCUT_KEYS.includes(key)) return false;

  return key !== THEME_KEY || e.shiftKey;
}

export function useShortcuts(shortcuts: Shortcuts) {
  useEffect(() => {
    function keys(e: KeyboardEvent) {
      if (e.defaultPrevented || e.isComposing) return;
      const key = e.key.toLowerCase();

      if (commandHeld(e) && shortcuts.toggle(key)) {
        e.preventDefault();

        return;
      }

      if (dialogOpen()) return;

      if (tabShortcut(e, key, shortcuts) || driveShortcut(e, key, shortcuts)) {
        e.preventDefault();

        return;
      }

      if (!plainShortcut(e, key)) return;
      e.preventDefault();
      shortcuts.run(key);
    }

    window.addEventListener("keydown", keys);

    return () => window.removeEventListener("keydown", keys);
  });
}
