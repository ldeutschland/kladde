import { useMemo, type KeyboardEvent } from "react";
import { Crop, FlipHorizontal2, RotateCcw, RotateCw } from "lucide-react";
import type { ImageDraft } from "./imageExport";
import { flipped, rotated } from "./marks";
import { FoundMarks, useFoundMarks } from "./foundMarks";
import type { T } from "../locale/locale";
import { fileId, type ViewerProps } from "./viewing";
import { Sheet } from "./Sheet";
import { CropActions, CropFrame } from "./CropFrame";
import { BLANK, imageLayout } from "./imageLayout";
import { saveImage } from "./saveImage";
import { useImageCrop } from "./useImageCrop";
import { useLoadedImage } from "./useLoadedImage";
import { FileArrival } from "./FileArrival";
import { useEditSave } from "./useEditSave";
import { useEditSession } from "./useEditSession";
import { usePens } from "./usePens";
import { useStage, useStageSize } from "./useStage";
import { useZoom } from "./useZoom";
import { findShortcut, isTyping, viewerKeys } from "./viewerKeys";
import { shownMarks, useFileFind } from "./useFileFind";
import { FileFindBar } from "./FileFindBar";
import { ViewerFrame } from "./ViewerFrame";
import { ViewerEnd } from "./ViewerEnd";
import { IconButton, MarkTools, ZoomControls } from "./ViewerControls";

type DraftUpdate = (draft: ImageDraft) => ImageDraft;

function ImageTools({
  t,
  crop,
  commit,
}: {
  t: T;
  crop: () => void;
  commit: (update: DraftUpdate) => void;
}) {
  const turn = (by: 90 | -90) =>
    commit((draft) => ({ ...draft, turn: rotated(draft.turn, by) }));

  return (
    <span className="viewergroup">
      <IconButton label={t("toolCrop")} icon={<Crop />} onClick={crop} />
      <IconButton
        label={t("rotateLeft")}
        icon={<RotateCcw />}
        onClick={() => turn(-90)}
      />
      <IconButton
        label={t("rotateRight")}
        icon={<RotateCw />}
        onClick={() => turn(90)}
      />
      <IconButton
        label={t("flipImage")}
        icon={<FlipHorizontal2 />}
        onClick={() =>
          commit((draft) => ({ ...draft, ...flipped(draft.turn, draft.flip) }))
        }
      />
    </span>
  );
}

function endingCrop<H extends { undo: () => void; redo: () => void }>(
  history: H,
  cancelCrop: () => void,
): H {
  return {
    ...history,
    undo: () => {
      cancelCrop();
      history.undo();
    },
    redo: () => {
      cancelCrop();
      history.redo();
    },
  };
}

function useImageViewer(props: ViewerProps) {
  const { book, entry, target, mobile } = props;
  const stage = useStage();
  const size = useStageSize(stage.element);
  const zoom = useZoom(stage);
  const pens = usePens(mobile ? "hand" : "pen");
  const crop = useImageCrop();
  const edits = useEditSession<ImageDraft>(BLANK, props);
  const session = {
    ...edits,
    history: endingCrop(edits.history, crop.cancel),
    leave: async () => {
      if (await edits.leave()) crop.cancel();
    },
  };
  const { image, waiting } = useLoadedImage(props);
  const source = useMemo(
    () => ({ space: book.id, doc: entry.id, file: fileId(target.url) }),
    [book.id, entry.id, target.url],
  );
  const found = useFoundMarks(source, target.page ?? 0, target.found);
  const find = useFileFind(source, target.found ?? "", 0);
  const saver = useEditSave(props, (copy) =>
    saveImage(props, image!.element, session.history.state, copy),
  );
  const draft = session.editing ? session.history.state : BLANK;
  const layout = imageLayout({
    image: image?.element,
    draft,
    cropping: !!crop.frame,
    stage: size,
    zoom: zoom.zoom,
    mobile,
  });

  return {
    stage,
    zoom,
    pens,
    session,
    image,
    waiting,
    doc: entry.id,
    found: shownMarks(find, 0, found),
    find,
    crop,
    saver,
    draft,
    layout,
  };
}

type ImageViewerState = ReturnType<typeof useImageViewer>;

function ImageStage({
  viewer,
  title,
  t,
}: {
  viewer: ImageViewerState;
  title: string;
  t: T;
}) {
  const { stage, zoom, pens, session, image, crop, draft, layout } = viewer;
  const { history, editing } = session;
  const { width, height, scale } = layout;

  return (
    <div
      className="viewerpaper"
      style={{ padding: layout.padding }}
      onDoubleClick={(event) =>
        !editing && zoom.toggle(event.clientX, event.clientY)
      }
    >
      {image ? (
        <Sheet
          width={width}
          height={height}
          turn={draft.turn}
          flip={draft.flip}
          view={layout.box}
          scale={scale}
          href={image.url}
          marks={draft.marks}
          tool={editing ? (crop.frame ? "crop" : pens.tool) : null}
          pen={pens.penFor(width, height)}
          change={
            editing
              ? (marks) => history.commit((current) => ({ ...current, marks }))
              : undefined
          }
          label={title}
        >
          {crop.frame && (
            <CropFrame
              frame={crop.frame}
              bounds={layout.whole}
              scale={scale}
              change={crop.setFrame}
            />
          )}
          {!editing && viewer.found && (
            <FoundMarks
              found={viewer.found}
              width={width}
              height={height}
              stage={stage.ref}
            />
          )}
        </Sheet>
      ) : (
        <FileArrival
          doc={viewer.doc}
          waiting={viewer.waiting}
          failed={image === null}
          t={t}
        />
      )}
    </div>
  );
}

export function ImageViewer(props: ViewerProps) {
  const { target, t, mobile } = props;
  const viewer = useImageViewer(props);
  const { stage, zoom, pens, session, image, crop, draft, layout } = viewer;
  const { history, editing } = session;
  const { find } = viewer;
  const title = target.name || t("image");

  function escape() {
    if (crop.frame) crop.cancel();
    else if (isTyping()) return;
    else if (editing) void session.leave();
    else if (find.open) find.hide();
    else props.close();
  }

  function keys(event: KeyboardEvent<HTMLElement>) {
    if (findShortcut(event, editing || !image, find.show)) return;
    viewerKeys(event, zoom, editing, history);
  }

  const tools = crop.frame ? (
    <CropActions
      t={t}
      apply={() => crop.apply(history, layout)}
      reset={() => crop.setFrame(layout.whole)}
      cancel={crop.cancel}
    />
  ) : (
    <MarkTools
      pens={pens}
      t={t}
      extra={
        <ImageTools
          t={t}
          crop={() => crop.start(draft, layout)}
          commit={history.commit}
        />
      }
    />
  );

  return (
    <ViewerFrame
      title={title}
      busy={viewer.saver.saving}
      close={() => void session.requestClose()}
      escape={escape}
      t={t}
      stage={stage.attach}
      keys={keys}
      center={!mobile && image && <ZoomControls zoom={zoom} t={t} />}
      end={
        <ViewerEnd
          viewer={props}
          session={session}
          saving={viewer.saver.saving}
          savable={!crop.frame}
          editable={!!image && !props.target.readOnly}
          edit={() => session.start(BLANK)}
          save={async (copy) => {
            if (image) await viewer.saver.save(copy);
          }}
          find={find.show}
        />
      }
      tools={editing && image ? tools : undefined}
      find={!editing && image && <FileFindBar find={find} t={t} />}
    >
      <ImageStage viewer={viewer} title={title} t={t} />
      {session.asking}
    </ViewerFrame>
  );
}
