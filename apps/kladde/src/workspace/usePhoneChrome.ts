import { useEffect, useRef, useState } from "react";
import type { Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import { followEdgeSwipe } from "./edgeSwipe";
import { showPicture, viewKey } from "./viewMemory";
import {
  dismissKeyboardOnTouch,
  followScrollDirection,
  followViewport,
  onChromeAction,
  showChrome,
  watchOverlays,
  type ChromeAction,
  type NativeMenus,
  type RootTab,
} from "../platform/chrome";
import { loadCapture } from "./lazyParts";
import { DRIVE_ROOT, folderOf } from "../drive/driveSteps";

interface PhoneChrome {
  mobile: boolean;
  t: T;
  tab: RootTab;
  page: Page | null | undefined;
  driveStep: string | null;
  theme: string;
  dark: boolean;
  behind: string;
  ai: boolean;
  menus: NativeMenus;
  nativeChrome: boolean;
  setNativeChrome: (shown: boolean) => void;
  act: (action: ChromeAction) => void;
  back: () => void;
}

function chromeLabels(t: T, folder: boolean) {
  return {
    home: t("home"),
    pages: t("pages"),
    search: t("search"),
    ai: t("ai"),
    add: t("createNew"),
    back: t("back"),
    favorite: t("favorite"),
    more: t(folder ? "driveFolderActions" : "more"),
    settings: t("settings"),
    drive: t("drive"),
  };
}

interface Gestures {
  act: (action: ChromeAction) => void;
  covered: (covered: boolean) => void;
  compact: (compact: boolean) => void;
  canSwipe: () => boolean;
  wideSwipe: () => boolean;
  back: () => void;
  under: (surface: HTMLElement) => HTMLElement | null;
}

function followPhone(gestures: Gestures) {
  void loadCapture();
  const stopActions = onChromeAction(gestures.act);
  const stopOverlays = watchOverlays(gestures.covered);
  const stopKeyboard = dismissKeyboardOnTouch();
  const stopViewport = followViewport();
  const stopScroll = followScrollDirection(gestures.compact);
  const stopSwipe = followEdgeSwipe({
    surface: () =>
      document.querySelector<HTMLElement>(
        ".phone .work > .document, .phone .work > .driveview",
      ),
    underlay: gestures.under,
    enabled: gestures.canSwipe,
    wide: gestures.wideSwipe,
    back: gestures.back,
  });

  return () => {
    stopSwipe();
    stopActions();
    stopOverlays();
    stopKeyboard();
    stopViewport();
    stopScroll();
  };
}

function useNativeBars(
  chrome: PhoneChrome,
  covered: boolean,
  compact: boolean,
) {
  const { mobile, t, page, theme, dark, behind, ai, setNativeChrome } = chrome;
  const folder = inFolder(chrome.driveStep);
  const driveRoot =
    !page &&
    (chrome.driveStep === DRIVE_ROOT ||
      (chrome.driveStep === null && chrome.tab === "drive"));
  const opened = !!page || folder,
    tab = chrome.driveStep ? "drive" : chrome.tab,
    favorite = !!page?.favorite,
    shownView = shownViewOf(chrome),
    menus = JSON.stringify(chrome.menus);

  useEffect(() => {
    if (!mobile) return;
    let current = true;

    void showChrome({
      bar: !covered,
      tab,
      top: covered
        ? "none"
        : page
          ? "page"
          : folder || driveRoot
            ? "folder"
            : "root",
      favorite,
      dark: theme === "system" ? null : dark,
      view: shownView,
      behind: opened ? behind : null,
      ai,
      compact,
      wide: swipesAnywhere(page),
      menus: JSON.parse(menus) as NativeMenus,
      labels: chromeLabels(t, folder),
    }).then((shown) => {
      if (current) setNativeChrome(shown);
    });

    return () => {
      current = false;
    };
  }, [
    mobile,
    covered,
    tab,
    opened,
    favorite,
    theme,
    dark,
    shownView,
    behind,
    ai,
    compact,
    menus,
    t,
  ]);
}

function inFolder(step: string | null) {
  return step !== null && folderOf(step) !== null;
}

function shownViewOf(chrome: PhoneChrome) {
  return chrome.driveStep ?? viewKey(chrome.page?.id ?? null, chrome.tab);
}

function swipesAnywhere(page: Page | null | undefined) {
  return !!page && page.kind !== "database";
}

function useCompactBar(view: string) {
  const [compact, setCompact] = useState(false);
  const [shownView, setShownView] = useState(view);

  if (view !== shownView) {
    setShownView(view);
    setCompact(false);
  }

  return [compact, setCompact] as const;
}

export function usePhoneChrome(chrome: PhoneChrome) {
  const [covered, setCovered] = useState(false);
  const [compact, setCompact] = useCompactBar(shownViewOf(chrome));
  const act = useRef(chrome.act),
    wide = useRef(false),
    swipeBack = useRef<(() => void) | null>(null),
    swipeUnder = useRef<(surface: HTMLElement) => HTMLElement | null>(
      () => null,
    );

  act.current = chrome.act;
  wide.current = swipesAnywhere(chrome.page);
  swipeBack.current =
    (chrome.page || inFolder(chrome.driveStep)) &&
    !covered &&
    !chrome.nativeChrome
      ? chrome.back
      : null;
  swipeUnder.current = (surface) => showPicture(chrome.behind, surface);
  useEffect(() => {
    if (!chrome.mobile) return;

    return followPhone({
      act: (action) =>
        action === "expand" ? setCompact(false) : act.current(action),
      covered: setCovered,
      compact: setCompact,
      canSwipe: () => !!swipeBack.current,
      wideSwipe: () => wide.current,
      back: () => swipeBack.current?.(),
      under: (surface) => swipeUnder.current(surface),
    });
  }, [chrome.mobile]);
  useNativeBars(chrome, covered, compact);

  return { compact, expand: () => setCompact(false) };
}
