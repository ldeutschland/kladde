import type { ChromeAction, MenuName } from "../platform/chrome";
import { DRIVE_ROOT } from "../drive/driveSteps";
import {
  addMenuEntries,
  pageMenuEntries,
  shownItems,
  type MenuEntry,
} from "./nativeMenus";
import { usePhoneChrome } from "./usePhoneChrome";
import { useShortcuts } from "./useShortcuts";
import { useStepGestures } from "./useStepGestures";
import type { WorkspaceActions } from "./workspaceActions";
import type { WorkspaceModel } from "./useWorkspaceModel";
import { quickActionsFor } from "./useWorkspaceViews";
import { pageMenuActionsFor } from "./WorkspacePopups";

type MenuEntries = Record<MenuName, MenuEntry[]>;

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
  });
  useStepGestures(mobile, {
    can: (direction) =>
      !overlays.modal && !overlays.popup && navigation.canStep(direction),
    go: (direction) => (direction < 0 ? actions.goBack() : navigation.nav(1)),
  });
  const menus = nativeMenuEntries(model, actions);

  return usePhoneChrome({
    mobile,
    t: model.t,
    tab: navigation.tab,
    page: navigation.page,
    theme: model.theme,
    dark: model.dark,
    behind: navigation.behind,
    ai: model.ai.policy.enabled,
    menus: { add: shownItems(menus.add), page: shownItems(menus.page) },
    nativeChrome: model.nativeChrome,
    setNativeChrome: model.setNativeChrome,
    act: (action) => runChromeAction(model, actions, action, menus),
    back: actions.goBack,
  });
}

function nativeMenuEntries(
  model: WorkspaceModel,
  actions: WorkspaceActions,
): MenuEntries {
  const { mobile, book, t, navigation, overlays } = model;
  const page = navigation.page;

  if (!mobile) return { add: [], page: [] };
  const add = addMenuEntries(t, quickActionsFor(model, actions));

  if (!page) return { add, page: [] };

  return {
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

  if (menu !== "add" && menu !== "page") return false;
  entries[menu].find((item) => item.id === id)?.run();

  return true;
}

function runShortcut(
  model: WorkspaceModel,
  actions: WorkspaceActions,
  key: string,
) {
  if (key === "p" || key === "k") actions.showSearch();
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
) {
  const { book, navigation, overlays } = model;
  const page = navigation.page;

  if (runMenuPick(menus, action)) return;
  if (action === "home" || action === "pages") navigation.showTab(action);
  if (action === "search") actions.showSearch();
  if (action === "ai" && model.ai.policy.enabled) actions.openAi();
  if (action === "back") actions.goBack();
  if (action === "settings") overlays.setModal("settings");
  if (action === "add") overlays.showSheet("add", book.id);
  if (action === "more" && page) overlays.showSheet("page", page.id);
  if (action === "favorite" && page)
    void book.change(page.id, { favorite: !page.favorite });
}
