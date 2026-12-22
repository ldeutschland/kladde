import {
  useCallback,
  useEffect,
  useState,
  type Dispatch,
  type DragEvent,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
  type SetStateAction,
} from "react";
import { HardDrive, SearchX, X } from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import {
  DRIVE_OFF,
  createFolder,
  driveItem,
  folderName,
  isInTrash,
  type DriveItem,
} from "./drive";
import { DriveOff } from "./DriveOff";
import {
  useDriveActions,
  useImport,
  type Announce,
  type DriveActions,
} from "./driveActions";
import { recordedCreation, stepDrive, useDriveUndo } from "./useDriveUndo";
import type { Direction } from "./driveUndo";
import { ToastArea, useToast } from "../workspace/Toasts";
import type { Toast } from "../workspace/types";
import { useStickyBar } from "./useStickyBar";
import { useBulkSync } from "./useBulkSync";
import { DriveTree } from "./DriveTree";
import { DriveStatusBar } from "./DriveStatusBar";
import { driveListing, sortChoice, type Listing } from "./driveListing";
import { NO_FILTERS, isFiltering } from "./searching";
import { DriveSyncing } from "./DriveSyncing";
import { useVersionUpload } from "./useVersionUpload";
import { PHOTO_TYPES, useUploadInto } from "./useUploadInto";
import { useFocusOnArrival } from "./useFocusOnArrival";
import { useHeads } from "./useHeads";
import { VersionsPanel } from "./VersionsPanel";
import { DriveInspector } from "./DriveInspector";
import { recalledView, rememberView, type ViewSettings } from "./driveLayout";
import { DriveList, type Dropping } from "./DriveList";
import { DrivePreview } from "./DrivePreview";
import { MoveSheet } from "./MoveSheet";
import { NOTHING, stillShown, type Selection } from "./driveSelection";
import {
  DRIVE_OFFLINE,
  DRIVE_RECENT,
  DRIVE_TRASH,
  driveStep,
  watchReveals,
} from "./driveSteps";
import { DriveOffline } from "./DriveOffline";
import { DrivePasteBar } from "./DrivePasteBar";
import { DriveRecent } from "./DriveRecent";
import { useFileStates } from "./fileStates";
import {
  useNativeSources,
  type NativePick,
  type PickSource,
} from "./nativePicking";
import { DriveToolbar } from "./DriveToolbar";
import {
  DriveFilterBar,
  DriveSearchResults,
  useDriveSearch,
} from "./DriveSearch";
import { DriveTrash } from "./DriveTrash";
import { useGuard } from "./guard";
import { useDrive } from "./useDrive";
import { usePhoneDrive } from "./usePhoneDrive";
import {
  DriveActionSheet,
  DriveToolBar,
  PhoneDriveHead,
  sheetEntries,
} from "./PhoneDriveHead";
import { itemMenu } from "./driveMenus";
import { previewKind } from "./previewKinds";
import { usePullRefresh } from "./usePullRefresh";
import { Panel } from "../ui/dialog";
import { command } from "../platform/native";

const PULL_BUSY = 48;

interface PhoneState {
  selecting: boolean;
  setSelecting: (on: boolean) => void;
  held: DriveItem | null;
  setHeld: (item: DriveItem | null) => void;
  info: DriveItem | null;
  setInfo: (item: DriveItem | null) => void;
  pick: (item: DriveItem) => void;
}

function usePhoneState(
  folder: string | null,
  select: (next: Selection) => void,
): PhoneState {
  const [selecting, setSelecting] = useState(false);
  const [held, setHeld] = useState<DriveItem | null>(null);
  const [info, setInfo] = useState<DriveItem | null>(null);
  const [shownFolder, setShownFolder] = useState(folder);

  if (folder !== shownFolder) {
    setShownFolder(folder);
    setSelecting(false);
  }

  return {
    selecting,
    setSelecting: (on) => {
      setSelecting(on);
      if (!on) select(NOTHING);
    },
    held,
    setHeld,
    info,
    setInfo,
    pick: (item) => {
      setSelecting(true);
      select({ ids: [item.id], anchor: item.id });
    },
  };
}

function heldEntries(phone: PhoneState, actions: DriveActions, t: T) {
  const item = phone.held;

  if (!item) return [];
  const extra = [
    {
      id: "select",
      title: t("driveSelect"),
      run: () => phone.pick(item),
    },
    {
      id: "info",
      title: t("driveInfo"),
      run: () => phone.setInfo(item),
    },
  ];

  return [...extra, ...sheetEntries(itemMenu(item, actions, t))];
}

function neighbour(
  items: DriveItem[],
  current: string | null,
  direction: 1 | -1,
) {
  const shown = items.filter((item) => previewKind(item));
  const at = shown.findIndex((item) => item.id === current);

  return at < 0 ? null : (shown[at + direction] ?? null);
}

interface DriveProps {
  step: string;
  notebook?: string;
  view?: string;
  folder: string | null;
  open: (step: string) => void;
  mobile?: boolean;
  nativeChrome?: boolean;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

function shownFolder(drive: Notebook, folder: string | null) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return page?.kind === "folder" && !page.archived ? page.id : null;
}

function parentStep(drive: Notebook, folder: string | null) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return page ? driveStep(treeParent(drive.pages, page)) : null;
}

function useFolderSelection(folder: string | null, order: string[]) {
  const [held, hold] = useState({ folder, selection: NOTHING });
  const selection =
    held.folder === folder ? stillShown(held.selection, order) : NOTHING;

  return {
    selection,
    select: (next: Selection) => hold({ folder, selection: next }),
  };
}

function useViewSettings() {
  const [view, setView] = useState(recalledView);
  const [inspecting, setInspecting] = useState(false);

  return {
    view,
    changeView: (next: Partial<ViewSettings>) => {
      const changed = { ...view, ...next };

      setView(changed);
      rememberView(changed);
    },
    inspecting,
    inspect: () => setInspecting((open) => !open),
  };
}

function typing(target: EventTarget) {
  return (
    target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement
  );
}

type ViewKeys = Record<string, () => void>;

function keyName(e: KeyboardEvent) {
  if (e.altKey) return "alt+" + e.code;

  return (e.shiftKey ? "shift+" : "") + e.key.toLowerCase();
}

function insideView(e: KeyboardEvent) {
  return e.target instanceof Node && e.currentTarget.contains(e.target);
}

function viewKeys(e: KeyboardEvent, handlers: ViewKeys) {
  const command = e.metaKey || e.ctrlKey;

  if (!command || typing(e.target) || !insideView(e)) return;
  const run = handlers[keyName(e)];

  if (!run) return;
  e.preventDefault();
  run();
}

function clipboardKeys(
  actions: DriveActions,
  chosen: string[],
  folder: string | null,
): ViewKeys {
  const withChosen = (run: (ids: string[]) => void) => () =>
    chosen.length > 0 && run(chosen);

  return {
    c: withChosen(actions.copy),
    d: withChosen(actions.duplicate),
    v: () => actions.paste(folder, false),
    "alt+KeyV": () => actions.paste(folder, true),
  };
}

function useReveals(drive: Notebook, actions: DriveActions) {
  useEffect(
    () =>
      watchReveals((id) => {
        const page = drive.pages.get(id);
        const item = page && driveItem(page);

        if (item && !isInTrash(drive, item)) actions.open(item);
      }),
    [drive, actions],
  );
}

function DriveSection({
  drive,
  adopted,
  ...props
}: DriveProps & { drive: Notebook; adopted: number }) {
  if (props.step === DRIVE_TRASH)
    return <DriveTrash {...props} drive={drive} />;
  if (props.step === DRIVE_RECENT)
    return <DriveRecent {...props} drive={drive} />;
  if (props.step === DRIVE_OFFLINE)
    return <DriveOffline {...props} drive={drive} />;

  return <DriveView {...props} drive={drive} adopted={adopted} />;
}

function SyncGate({
  drive,
  props,
  children,
}: {
  drive: Notebook;
  props: DriveProps;
  children: ReactNode;
}) {
  const sync = useBulkSync(drive.id);

  if (!sync.blocked) return children;

  return (
    <DriveSyncing
      sync={sync}
      step={props.step}
      t={props.t}
      lang={props.lang}
      viewRef={props.viewRef}
    />
  );
}

export function DriveArea(props: DriveProps) {
  const { drive, adopted, error } = useDrive();

  if (error.includes(DRIVE_OFF)) return <DriveOff t={props.t} />;
  if (error)
    return (
      <article className="driveview">
        <p className="driveproblem" role="alert">
          {props.t("driveFailed")}
        </p>
      </article>
    );
  if (!drive) return <article className="driveview" aria-busy="true" />;

  return (
    <SyncGate drive={drive} props={props}>
      <DriveSection {...props} drive={drive} adopted={adopted} />
    </SyncGate>
  );
}

function useViewDrop(receive: (transfer: DataTransfer) => void) {
  const [dropping, setDropping] = useState(false);

  return {
    dropping,
    handlers: {
      onDragOver: (e: DragEvent) => {
        if (!carriesFiles(e)) return;
        allowDrop(e, "copy");
        setDropping(true);
      },
      onDragLeave: (e: DragEvent) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null))
          setDropping(false);
      },
      onDropCapture: () => setDropping(false),
      onDrop: (e: DragEvent) => {
        if (!carriesFiles(e)) return;
        e.preventDefault();
        receive(e.dataTransfer);
      },
    },
  };
}

function Problem({
  problem,
  dismiss,
  t,
}: {
  problem: string;
  dismiss: () => void;
  t: T;
}) {
  if (!problem) return null;

  return (
    <div className="drivealert" role="alert">
      <p className="driveproblem">{problem}</p>
      <button aria-label={t("close")} title={t("close")} onClick={dismiss}>
        <X />
      </button>
    </div>
  );
}

function Adopted({ adopted, t }: { adopted: number; t: T }) {
  if (!adopted) return null;

  return (
    <p className="drivenote">
      {t("driveAdopted").replace("{count}", String(adopted))}
    </p>
  );
}

function useBusyToast(busy: string, setToast: Dispatch<SetStateAction<Toast>>) {
  useEffect(() => {
    if (!busy) return;
    const shown: Toast = { text: busy, busy: true };

    setToast(shown);

    return () => setToast((now) => (now === shown ? null : now));
  }, [busy, setToast]);
}

function DriveView({
  drive,
  adopted,
  ...props
}: DriveProps & { drive: Notebook; adopted: number }) {
  const { t, lang, step, viewRef } = props;
  const [problem, setProblem] = useState("");
  const guard = useGuard(setProblem);
  const settings = useViewSettings();
  const folder = shownFolder(drive, props.folder);
  const search = useDriveSearch(drive, folder, t("drive"));
  const listFilters = search.active ? NO_FILTERS : search.filters;
  const listing = driveListing(
    drive,
    folder,
    settings.view,
    listFilters,
    lang,
    t,
  );
  const items = listing.items;
  const { selection, select } = useFolderSelection(
    folder,
    search.active ? [] : items.map((item) => item.id),
  );
  const importing = useImport(drive, t, guard);
  const sources = useNativeSources();
  const nativePick = (source: PickSource): NativePick | null =>
    sources.includes(source)
      ? (target) => importing.native(source, target)
      : null;
  const upload = useUploadInto(importing.picked, nativePick("files"));
  const photos = useUploadInto(
    importing.picked,
    nativePick("photos"),
    PHOTO_TYPES,
  );
  const scan = nativePick("scan");
  const version = useVersionUpload(drive, t, guard, sources.includes("files"));
  const toasts = useToast();
  const announce: Announce = (text, undo) => toasts.setToast({ text, undo });
  const problemNote = (
    <Problem problem={problem} dismiss={() => setProblem("")} t={t} />
  );
  const { actions, ask, asking, shown, setShown, ...more } = useDriveActions({
    drive,
    folder,
    mobile: props.mobile,
    open: props.open,
    uploads: {
      into: upload.open,
      version: version.open,
      dropVersion: version.drop,
    },
    t,
    guard,
    announce,
  });
  const history = useDriveUndo(drive);
  const travel = (direction: Direction) =>
    guard(async () => {
      const outcome = await stepDrive(drive, direction);

      if (outcome === "none") return;
      announce(
        t(
          outcome === "changed"
            ? "driveUndoChanged"
            : direction === "undo"
              ? "driveUndone"
              : "driveRedone",
        ),
      );
    });
  const drop = useViewDrop((transfer) => importing.dropped(transfer, folder));
  const filters = search.filtering && (
    <DriveFilterBar search={search} folder={folder} t={t} />
  );
  const up = parentStep(drive, folder);
  const goUp = () => up !== null && props.open(up);
  const keys = {
    z: () => {
      if (history.canUndo) travel("undo");
    },
    "shift+z": () => {
      if (history.canRedo) travel("redo");
    },
    i: settings.inspect,
    f: () => search.field.current?.focus(),
    arrowup: goUp,
    ...clipboardKeys(actions, selection.ids, folder),
  };

  const stepPreview = (direction: 1 | -1) => {
    const next = neighbour(items, shown?.entry.id ?? null, direction);

    if (next) actions.open(next);
  };

  useFocusOnArrival(folder, viewRef);
  useReveals(drive, actions);
  useStickyBar(viewRef);
  useBusyToast(version.busy || more.busy, toasts.setToast);
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (name?.trim())
        await recordedCreation(drive, async () => {
          const made = createFolder(drive, name, folder);

          await drive.flush();

          return made;
        });
    });
  const title = folderName(drive, folder, t("drive"));
  const chosen = items.filter((item) => selection.ids.includes(item.id));
  const phoneState = usePhoneState(folder, select);
  const refresh = useCallback(
    () => command("sync_now", { space: drive.id }),
    [drive.id],
  );
  const pulling = usePullRefresh(viewRef, props.mobile ? refresh : null);
  const phone = usePhoneDrive({
    mobile: !!props.mobile,
    title,
    folder: folder !== null,
    view: settings.view,
    changeView: settings.changeView,
    newFolder,
    photos: () => photos.open(folder),
    files: () => upload.open(folder),
    scan: scan && (() => scan(folder)),
    refresh: () => guard(refresh),
    selecting: phoneState.selecting,
    setSelecting: phoneState.setSelecting,
    chosen,
    actions,
    filtering: search.filtering,
    toggleFilters: () =>
      search.filtering ? search.reset() : search.setFiltering(true),
    t,
  });

  return (
    <article
      className="driveview"
      ref={viewRef}
      data-view={props.view ?? step}
      tabIndex={-1}
      data-drop={drop.dropping || undefined}
      data-tree={(!props.mobile && settings.view.tree) || undefined}
      onKeyDown={(e) => !shown && viewKeys(e, keys)}
      {...drop.handlers}
    >
      {pulling.pull > 0 || pulling.busy ? (
        <div
          className="drivepull"
          style={{ height: pulling.busy ? PULL_BUSY : pulling.pull }}
          aria-busy={pulling.busy}
        />
      ) : null}
      {props.mobile ? (
        <PhoneDriveHead
          drive={drive}
          title={title}
          step={step}
          open={props.open}
          ask={ask}
          guard={guard}
          t={t}
          lang={lang}
        />
      ) : (
        <DriveToolbar
          drive={drive}
          folder={folder}
          open={props.open}
          actions={actions}
          receive={importing.dropped}
          picked={importing.picked}
          nativePick={nativePick}
          newFolder={newFolder}
          {...settings}
          search={search}
          chosen={selection.ids}
          clearSelection={() => select(NOTHING)}
          below={
            <>
              {filters}
              {problemNote}
            </>
          }
          ask={ask}
          guard={guard}
          t={t}
          lang={lang}
        />
      )}
      {props.mobile && filters}
      {props.mobile && problemNote}
      <Adopted adopted={adopted} t={t} />
      <DriveBody
        drive={drive}
        folder={folder}
        listing={listing}
        results={
          search.active && (
            <DriveSearchResults
              search={search}
              drive={drive}
              openItem={actions.open}
              open={props.open}
              actions={actions}
              t={t}
              lang={lang}
            />
          )
        }
        resetFilters={
          isFiltering(listFilters) ? () => search.setFilters(NO_FILTERS) : null
        }
        open={props.open}
        settings={settings}
        selection={selection}
        select={select}
        actions={actions}
        receive={importing.dropped}
        mobile={props.mobile}
        selecting={phoneState.selecting}
        hold={phoneState.setHeld}
        notebook={props.notebook}
        openPage={props.open}
        t={t}
        lang={lang}
      />
      {props.mobile && !phoneState.selecting && !search.active && (
        <DrivePasteBar drive={drive} folder={folder} actions={actions} t={t} />
      )}
      {phoneState.selecting && !props.nativeChrome && (
        <DriveToolBar
          entries={phone.menus.tools}
          label={t("driveSelected").replace("{count}", String(chosen.length))}
        />
      )}
      {phoneState.held && (
        <DriveActionSheet
          title={phoneState.held.name}
          entries={heldEntries(phoneState, actions, t)}
          close={() => phoneState.setHeld(null)}
          t={t}
        />
      )}
      {phoneState.info && (
        <Panel
          title={phoneState.info.name}
          t={t}
          close={() => phoneState.setInfo(null)}
          className="driveinfosheet"
        >
          <DriveInspector
            drive={drive}
            chosen={[phoneState.info]}
            t={t}
            lang={lang}
            close={() => phoneState.setInfo(null)}
            versions={actions.versions}
            notebook={props.notebook}
            openPage={props.open}
          />
        </Panel>
      )}
      {phone.sheet && (
        <DriveActionSheet
          title={phone.sheet === "add" ? t("createNew") : title}
          entries={phone.sheet === "add" ? phone.menus.add : phone.menus.more}
          close={phone.close}
          t={t}
        />
      )}
      {shown && (
        <DrivePreview
          drive={drive}
          shown={shown}
          mobile={props.mobile}
          step={props.mobile ? (direction) => stepPreview(direction) : null}
          t={t}
          lang={lang}
          notify={setProblem}
          show={setShown}
          close={() => setShown(null)}
        />
      )}
      {more.versioned && (
        <VersionsPanel
          drive={drive}
          item={more.versioned}
          t={t}
          lang={lang}
          ask={ask}
          guard={guard}
          open={(entry, revision) =>
            more.versioned && more.openRevision(more.versioned, entry, revision)
          }
          save={(entry, revision) =>
            more.versioned && more.saveRevision(more.versioned, entry, revision)
          }
          newVersion={actions.newVersion}
          close={more.stopVersions}
        />
      )}
      {more.moving && (
        <MoveSheet
          drive={drive}
          ids={more.moving}
          start={folder}
          mobile={props.mobile}
          ask={ask}
          guard={guard}
          t={t}
          lang={lang}
          move={(target) => {
            actions.move(more.moving ?? [], target);
            more.stopMoving();
            if (props.mobile) phoneState.setSelecting(false);
          }}
          close={more.stopMoving}
        />
      )}
      {upload.input}
      {photos.input}
      {version.input}
      {asking}
      <ToastArea toasts={toasts} t={t} />
    </article>
  );
}

interface BodyProps {
  drive: Notebook;
  folder: string | null;
  listing: Listing;
  results: ReactNode;
  resetFilters: (() => void) | null;
  open: (step: string) => void;
  settings: ReturnType<typeof useViewSettings>;
  selection: Selection;
  select: (next: Selection) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  mobile?: boolean;
  selecting?: boolean;
  hold?: (item: DriveItem) => void;
  notebook?: string;
  openPage?: (id: string) => void;
  t: T;
  lang: string;
}

function DriveTreePane(props: BodyProps) {
  if (props.mobile || !props.settings.view.tree) return null;

  return (
    <DriveTree
      drive={props.drive}
      folder={props.folder}
      open={props.open}
      actions={props.actions}
      receive={props.receive}
      t={props.t}
      lang={props.lang}
    />
  );
}

function DriveContents({
  props,
  chosen,
}: {
  props: BodyProps;
  chosen: DriveItem[];
}) {
  const { drive, listing, settings, selection } = props;
  const { view, changeView } = settings;
  const states = useFileStates(drive, listing.items);
  const conflicts = useHeads(drive, listing.items);

  if (!listing.items.length)
    return listing.total ? (
      <DriveNoMatch reset={props.resetFilters} t={props.t} />
    ) : (
      <DriveEmpty t={props.t} root={!props.folder} mobile={props.mobile} />
    );

  return (
    <>
      <DriveList
        {...props}
        space={drive.id}
        items={listing.items}
        sections={listing.sections}
        folderCounts={listing.folderCounts}
        sorting={{
          sort: view.sort,
          descending: view.descending,
          choose: (sort) => changeView(sortChoice(view, sort)),
        }}
        states={states}
        conflicts={conflicts}
        layout={view.layout}
        large={view.large}
        selection={selection}
        resize={(large) => changeView({ large })}
      />
      {!props.mobile && (
        <DriveStatusBar
          listing={listing}
          chosen={chosen}
          resetFilters={props.resetFilters}
          t={props.t}
          lang={props.lang}
        />
      )}
    </>
  );
}

function DriveBody(props: BodyProps) {
  const { drive, listing, settings, selection } = props;
  const chosen = listing.items.filter((item) =>
    selection.ids.includes(item.id),
  );

  return (
    <div className="drivebody">
      <DriveTreePane {...props} />
      <div className="drivemain">
        {props.results || <DriveContents props={props} chosen={chosen} />}
      </div>
      {settings.inspecting && !props.results && !props.mobile && (
        <DriveInspector
          drive={drive}
          chosen={chosen}
          t={props.t}
          lang={props.lang}
          close={settings.inspect}
          versions={props.actions.versions}
          notebook={props.notebook}
          openPage={props.openPage}
        />
      )}
    </div>
  );
}

function DriveNoMatch({ reset, t }: { reset: (() => void) | null; t: T }) {
  return (
    <div className="driveempty">
      <SearchX />
      <p>{t("driveNoHits")}</p>
      {reset && <button onClick={reset}>{t("driveResetFilters")}</button>}
    </div>
  );
}

function DriveEmpty({
  t,
  root,
  mobile,
}: {
  t: T;
  root: boolean;
  mobile?: boolean;
}) {
  const word = mobile ? "driveEmptyPhone" : "driveEmpty";

  return (
    <div className="driveempty">
      <HardDrive />
      <p>{root ? t(word) : t("driveFolderEmpty")}</p>
      <small>{t("driveEncrypted")}</small>
    </div>
  );
}
