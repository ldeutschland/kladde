import { useEffect } from "react";
import { isTauri } from "@tauri-apps/api/core";
import type { T } from "../locale/locale";
import { command } from "./native";

function menuBarLabels(t: T) {
  return {
    open: t("menuBarOpen"),
    reveal: t("menuBarReveal"),
    quit: t("menuBarQuit"),
    idle: t("menuBarIdle"),
    transferring: t("menuBarTransferring"),
    paused: t("menuBarPaused"),
    closed: t("menuBarClosed"),
  };
}

export function useMenuBar(t: T) {
  useEffect(() => {
    if (!isTauri()) return;
    void command("menu_bar_labels", { labels: menuBarLabels(t) }).catch(
      () => undefined,
    );
  }, [t]);
}
