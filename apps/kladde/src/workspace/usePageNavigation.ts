import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import type { Entry, Notebook } from "../notebook/notebook";
import { isDriveStep } from "../drive/driveSteps";
import { rememberScreen, type RootTab } from "../platform/chrome";
import { rememberView, restoreView, viewKey } from "./viewMemory";
import {
  activeTab,
  addTab,
  moveInHistory,
  startTabs,
  stepKey,
  tabPage,
  visit,
  type TabSet,
} from "./tabs";

interface NavigationOptions {
  book: Notebook;
  mobile: boolean;
  nativeChrome: boolean;
  leave: () => void;
}

function reachablePage(book: Notebook, target: string | null) {
  if (isDriveStep(target)) return target;
  const found = target ? book.pages.get(target) : undefined;

  return found && !found.archived ? target : null;
}

function useShownPage({
  book,
  mobile,
  nativeChrome,
  leave,
}: NavigationOptions) {
  const [id, setId] = useState<string | null>(null);
  const [entry, setEntry] = useState<Entry | null>(null);
  const latest = useRef(0);
  const view = useRef<HTMLElement>(null);
  const restoring = useRef(false);
  const show = useCallback(
    async (target: string | null, restore = false) => {
      const token = ++latest.current;

      await book.flush();
      const next =
        target && !isDriveStep(target) ? await book.load(target) : null;

      if (nativeChrome) await rememberScreen(view.current?.dataset.view);
      if (token !== latest.current) return false;
      rememberView(view.current, mobile && !nativeChrome);
      restoring.current = restore;
      setEntry(next);
      setId(target);
      leave();

      return true;
    },
    [book, mobile, nativeChrome, leave],
  );

  return { id, entry, view, restoring, show };
}

function useViewRestore(
  view: RefObject<HTMLElement | null>,
  restoring: RefObject<boolean>,
  entry: Entry | null,
  tab: RootTab,
) {
  useLayoutEffect(() => {
    if (!restoring.current || !view.current) return;
    restoring.current = false;
    restoreView(view.current);
  }, [entry, tab]);
}

export function usePageNavigation(options: NavigationOptions) {
  const { book } = options;
  const { id, entry, view, restoring, show } = useShownPage(options);
  const [tab, setTab] = useState<RootTab>("home");
  const [tabSet, setTabSet] = useState<TabSet>(startTabs);
  const page = id ? book.pages.get(id) : null;
  const driveStep = isDriveStep(id) ? id : null;
  const open = useCallback(
    async (target: string | null) => {
      if (await show(target)) setTabSet((set) => visit(set, target));
    },
    [show],
  );
  const reachable = (target: string | null) => reachablePage(book, target);
  const switchTo = (next: TabSet | null) => {
    if (!next) return Promise.resolve(false);
    setTabSet(next);

    return show(reachable(tabPage(activeTab(next))), true);
  };
  const nav = (direction: number) => switchTo(moveInHistory(tabSet, direction));
  const openInNewTab = (target: string | null) => {
    const next = addTab(tabSet, target);

    if (next) void switchTo(next);

    return !!next;
  };
  const previousStep = moveInHistory(tabSet, -1);
  const behind = viewKey(
    previousStep ? reachable(tabPage(activeTab(previousStep))) : null,
    tab,
  );

  async function goBack() {
    if (previousStep) return switchTo(previousStep);
    const shown = await show(null, true);

    if (shown) setTabSet((set) => visit(set, null));

    return shown;
  }

  function showTab(next: RootTab) {
    rememberView(view.current, false);
    restoring.current = !id;
    setTab(next);
    if (id) void open(null);
  }

  function canStep(direction: number) {
    if (direction > 0) return !!moveInHistory(tabSet, 1);

    return !!page || !!driveStep || !!previousStep;
  }

  useViewRestore(view, restoring, entry, tab);

  return {
    id,
    page,
    driveStep,
    entry,
    tab,
    tabSet,
    setTabSet,
    step: stepKey(tabSet),
    backStep: previousStep && stepKey(previousStep),
    view,
    behind,
    open,
    show,
    reachable,
    switchTo,
    nav,
    openInNewTab,
    goBack,
    showTab,
    canStep,
  };
}
