import type { ChromeAction, MenuName } from "../platform/chrome";
import { DRIVE_ROOT } from "../drive/driveSteps";
import {
  addMenuEntries,
  pageMenuEntries,
  shownItems,
  type MenuEntry,
} from "./nativeMenus";
import { usePhoneChrome } from "./usePhoneChrome";
import { useDriveMenus, type DriveMenus } from "../drive/phoneMenus";
import { useShortcuts } from "./useShortcuts";
import { useStepGestures } from "./useStepGestures";
import type { Modal } from "./types";
import type { WorkspaceActions } from "./workspaceActions";
import type { WorkspaceModel } from "./useWorkspaceModel";
import { quickActionsFor } from "./useWorkspaceViews";
import { pageMenuActionsFor } from "./WorkspacePopups";

type MenuEntries = Record<MenuName, MenuEntry[]>;

const PANEL_KEYS = new Map<string, Modal>([
  ["k", "search"],
  ["p", "search"],
  [",", "settings"],
  ["/", "shortcuts"],
  ["?", "shortcuts"],
]);
const PANELS = new Set(PANEL_KEYS.values());

export function useWorkspaceInput(
  model: WorkspaceModel,
  actions: WorkspaceActions,
) {
  const { mobile, navigation, overlays } = model;

  useShortcuts({
    tabs: mobile ? null : navigation.tabSet,
    switchTo: navigation.switchTo,
    newTab: () => actions.openTab(null),
    drive: () => void navigation.open(DRIVE_ROOT),
    run: (key) => runShortcut(model, actions, key),
    toggle: (key) => togglePanel(model, actions, key),
  });
  useStepGestures(mobile, {
    can: (direction) =>
      !overlays.modal && !overlays.popup && navigation.canStep(direction),
    go: (direction) => (direction < 0 ? actions.goBack() : navigation.nav(1)),
  });
  const driveMenus = useDriveMenus();
  const shownDrive = inDrive(model) ? driveMenus : null;
  const menus = nativeMenuEntries(model, actions, shownDrive);

  return usePhoneChrome({
    mobile,
    t: model.t,
    tab: navigation.tab,
    page: navigation.page,
    driveStep: navigation.driveStep,
    theme: model.theme,
    dark: model.dark,
    behind: navigation.behind,
    ai: model.ai.policy.enabled,
    menus: {
      add: shownItems(menus.add),
      page: shownItems(menus.page),
      tool: shownItems(menus.tool),
    },
    nativeChrome: model.nativeChrome,
    setNativeChrome: model.setNativeChrome,
    act: (action) => runChromeAction(model, actions, action, menus, shownDrive),
    back: actions.goBack,
  });
}

export function inDrive(model: WorkspaceModel) {
  const { navigation } = model;

  return (
    !!navigation.driveStep || (navigation.tab === "drive" && !navigation.page)
  );
}

function nativeMenuEntries(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  drive: DriveMenus | null,
): MenuEntries {
  const { mobile, book, t, navigation, overlays } = model;
  const page = navigation.page;

  if (!mobile) return { add: [], page: [], tool: [] };
  if (drive) return { add: drive.add, page: drive.more, tool: drive.tools };
  if (inDrive(model)) return { add: [], page: [], tool: [] };
  const add = addMenuEntries(t, quickActionsFor(model, actions));

  if (!page) return { add, page: [], tool: [] };

  return {
    tool: [],
    add,
    page: pageMenuEntries({
      book,
      page,
      t,
      aiOn: model.ai.policy.enabled,
      actions: pageMenuActionsFor({ ...model, ...actions }),
      chooseRole: () => overlays.showSheet("ai", page.id),
    }),
  };
}

function runMenuPick(entries: MenuEntries, action: ChromeAction) {
  const [menu, id] = action.split(":");

  if (menu !== "add" && menu !== "page" && menu !== "tool") return false;
  entries[menu].find((item) => item.id === id)?.run();

  return true;
}

function openPanel(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  panel: Modal,
) {
  if (panel === "search") actions.showSearch();
  else model.overlays.setModal(panel);
}

function togglePanel(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  key: string,
) {
  const panel = PANEL_KEYS.get(key);
  const shown = model.overlays.modal;

  if (!panel) return false;
  if (shown && !PANELS.has(shown)) return true;
  if (shown === "search") model.search.setReturnTo(null);
  if (shown === panel) model.overlays.setModal(null);
  else openPanel(model, actions, panel);

  return true;
}

function runShortcut(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  key: string,
) {
  if (key === "f") actions.findInPage();
  if (key === "n") actions.create();
  if (key === "[") model.navigation.nav(-1);
  if (key === "]") model.navigation.nav(1);
  if (key === "\\") model.setSide(!model.side);
  if (key === "l")
    model.book.settings.set("theme", model.dark ? "light" : "dark");
  if (key === "j" && model.ai.policy.enabled) actions.toggleAi();
}

function runChromeAction(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  action: ChromeAction,
  menus: MenuEntries,
  drive: DriveMenus | null,
) {
  const { book, navigation, overlays } = model;
  const page = navigation.page;

  if (runMenuPick(menus, action)) return;
  if (drive && action === "add") return drive.showAdd();
  if (drive && action === "more") return drive.showMore();
  if (inDrive(model) && (action === "add" || action === "more")) return;
  if (action === "home" || action === "pages" || action === "drive")
    navigation.showTab(action);
  if (action === "search") actions.showSearch();
  if (action === "ai" && model.ai.policy.enabled) actions.openAi();
  if (action === "back") actions.goBack();
  if (action === "settings") overlays.setModal("settings");
  if (action === "add") overlays.showSheet("add", book.id);
  if (action === "more" && page) overlays.showSheet("page", page.id);
  if (action === "favorite" && page)
    void book.change(page.id, { favorite: !page.favorite });
}
