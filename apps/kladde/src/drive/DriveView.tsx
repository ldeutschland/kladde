import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
  type KeyboardEvent,
  type RefObject,
} from "react";
import { HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { treeParent, type Notebook } from "../notebook/notebook";
import { allowDrop, carriesFiles } from "../ui/dragDrop";
import {
  DRIVE_OFF,
  childPages,
  createFolder,
  driveItem,
  isInTrash,
  type DriveItem,
} from "./drive";
import { DriveOff } from "./DriveOff";
import { useDriveActions, useImport, type DriveActions } from "./driveActions";
import { DriveInspector } from "./DriveInspector";
import {
  recalledView,
  rememberView,
  sortedItems,
  type ViewSettings,
} from "./driveLayout";
import { DriveList, type Dropping } from "./DriveList";
import { DrivePreview } from "./DrivePreview";
import { MoveSheet } from "./MoveSheet";
import { NOTHING, stillShown, type Selection } from "./driveSelection";
import {
  DRIVE_RECENT,
  DRIVE_TRASH,
  driveStep,
  watchReveals,
} from "./driveSteps";
import { DriveRecent } from "./DriveRecent";
import { useFileStates } from "./fileStates";
import { DriveToolbar } from "./DriveToolbar";
import {
  DriveFilterBar,
  DriveSearchResults,
  useDriveSearch,
} from "./DriveSearch";
import { DriveTrash } from "./DriveTrash";
import { useGuard } from "./guard";
import { useDrive } from "./useDrive";

interface DriveProps {
  step: string;
  folder: string | null;
  open: (step: string) => void;
  t: T;
  lang: string;
  viewRef: RefObject<HTMLElement | null>;
}

function shownFolder(drive: Notebook, folder: string | null) {
  const page = folder ? drive.pages.get(folder) : undefined;

  return page?.kind === "folder" && !page.archived ? page.id : null;
}

function childrenOf(
  drive: Notebook,
  folder: string | null,
  view: ViewSettings,
  lang: string,
) {
  const items = childPages(drive, folder).flatMap(
    (page) => driveItem(page) ?? [],
  );

  return sortedItems(items, view, lang);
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

function viewKeys(e: KeyboardEvent, handlers: ViewKeys) {
  const command = e.metaKey || e.ctrlKey;

  if (!command || e.shiftKey || typing(e.target)) return;
  const run = handlers[e.altKey ? "alt+" + e.code : e.key.toLowerCase()];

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

function useUploadInto(picked: (files: File[], target: string | null) => void) {
  const input = useRef<HTMLInputElement | null>(null);
  const target = useRef<string | null>(null);

  return {
    open: (folder: string) => {
      target.current = folder;
      input.current?.click();
    },
    input: (
      <input
        ref={input}
        type="file"
        multiple
        className="hidden"
        tabIndex={-1}
        aria-hidden="true"
        onChange={(e) => {
          picked(Array.from(e.currentTarget.files ?? []), target.current);
          e.currentTarget.value = "";
        }}
      />
    ),
  };
}

function useFocusOnArrival(
  folder: string | null,
  viewRef: RefObject<HTMLElement | null>,
) {
  const arrived = useRef<string | null | undefined>(undefined);

  useEffect(() => {
    if (arrived.current === folder) return;
    arrived.current = folder;
    const view = viewRef.current;

    (view?.querySelector<HTMLElement>("[role=listbox]") ?? view)?.focus({
      preventScroll: true,
    });
  }, [folder, viewRef]);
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
  if (props.step === DRIVE_TRASH)
    return <DriveTrash {...props} drive={drive} />;
  if (props.step === DRIVE_RECENT)
    return <DriveRecent {...props} drive={drive} />;

  return <DriveView {...props} drive={drive} adopted={adopted} />;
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
      onDragLeave: (e: DragEvent) =>
        e.currentTarget === e.target && setDropping(false),
      onDrop: (e: DragEvent) => {
        setDropping(false);
        if (!carriesFiles(e)) return;
        e.preventDefault();
        receive(e.dataTransfer);
      },
    },
  };
}

function Notes({
  adopted,
  busy,
  problem,
  t,
}: {
  adopted: number;
  busy: string;
  problem: string;
  t: T;
}) {
  return (
    <>
      {adopted > 0 && (
        <p className="drivenote">
          {t("driveAdopted").replace("{count}", String(adopted))}
        </p>
      )}
      {busy && (
        <p className="drivenote" role="status">
          {busy}
        </p>
      )}
      {problem && (
        <p className="driveproblem" role="alert">
          {problem}
        </p>
      )}
    </>
  );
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
  const items = childrenOf(drive, folder, settings.view, lang);
  const { selection, select } = useFolderSelection(
    folder,
    items.map((item) => item.id),
  );
  const importing = useImport(drive, t, guard);
  const upload = useUploadInto(importing.picked);
  const { actions, ask, asking, shown, setShown, ...more } = useDriveActions(
    drive,
    folder,
    props.open,
    upload.open,
    t,
    guard,
  );
  const drop = useViewDrop((transfer) => importing.dropped(transfer, folder));
  const search = useDriveSearch(drive, folder, t("drive"));
  const up = parentStep(drive, folder);
  const goUp = () => up !== null && props.open(up);
  const keys = {
    i: settings.inspect,
    f: () => search.field.current?.focus(),
    arrowup: goUp,
    ...clipboardKeys(actions, selection.ids, folder),
  };

  useFocusOnArrival(folder, viewRef);
  useReveals(drive, actions);
  const newFolder = () =>
    guard(async () => {
      const name = await ask(t("newFolder"), "");

      if (name?.trim()) createFolder(drive, name, folder);
      await drive.flush();
    });

  return (
    <article
      className="driveview"
      ref={viewRef}
      data-view={step}
      tabIndex={-1}
      data-drop={drop.dropping || undefined}
      onKeyDown={(e) => !shown && viewKeys(e, keys)}
      {...drop.handlers}
    >
      <DriveToolbar
        drive={drive}
        folder={folder}
        open={props.open}
        actions={actions}
        receive={importing.dropped}
        picked={importing.picked}
        newFolder={newFolder}
        {...settings}
        search={search}
        ask={ask}
        guard={guard}
        t={t}
        lang={lang}
      />
      {search.filtering && (
        <DriveFilterBar search={search} folder={folder} t={t} />
      )}
      <Notes
        adopted={adopted}
        busy={importing.busy || more.busy}
        problem={problem}
        t={t}
      />
      {search.active ? (
        <DriveSearchResults
          search={search}
          drive={drive}
          openItem={actions.open}
          open={props.open}
          t={t}
          lang={lang}
        />
      ) : (
        <DriveBody
          drive={drive}
          folder={folder}
          items={items}
          settings={settings}
          selection={selection}
          select={select}
          actions={actions}
          receive={importing.dropped}
          t={t}
          lang={lang}
        />
      )}
      {shown && (
        <DrivePreview
          drive={drive}
          shown={shown}
          t={t}
          notify={setProblem}
          close={() => setShown(null)}
        />
      )}
      {more.moving && (
        <MoveSheet
          drive={drive}
          ids={more.moving}
          start={folder}
          ask={ask}
          guard={guard}
          t={t}
          lang={lang}
          move={(target) => {
            actions.move(more.moving ?? [], target);
            more.stopMoving();
          }}
          close={more.stopMoving}
        />
      )}
      {upload.input}
      {asking}
    </article>
  );
}

interface BodyProps {
  drive: Notebook;
  folder: string | null;
  items: DriveItem[];
  settings: ReturnType<typeof useViewSettings>;
  selection: Selection;
  select: (next: Selection) => void;
  actions: DriveActions;
  receive: Dropping["dropped"];
  t: T;
  lang: string;
}

function DriveBody({ drive, items, settings, selection, ...props }: BodyProps) {
  const { view, changeView } = settings;
  const states = useFileStates(drive, items);

  return (
    <div className="drivebody">
      <div className="drivemain">
        {items.length ? (
          <DriveList
            {...props}
            space={drive.id}
            items={items}
            states={states}
            layout={view.layout}
            large={view.large}
            selection={selection}
            resize={(large) => changeView({ large })}
          />
        ) : (
          <DriveEmpty t={props.t} root={!props.folder} />
        )}
      </div>
      {settings.inspecting && (
        <DriveInspector
          drive={drive}
          chosen={items.filter((item) => selection.ids.includes(item.id))}
          t={props.t}
          lang={props.lang}
          close={settings.inspect}
        />
      )}
    </div>
  );
}

function DriveEmpty({ t, root }: { t: T; root: boolean }) {
  return (
    <div className="driveempty">
      <HardDrive />
      <p>{root ? t("driveEmpty") : t("driveFolderEmpty")}</p>
      <small>{t("driveEncrypted")}</small>
    </div>
  );
}
