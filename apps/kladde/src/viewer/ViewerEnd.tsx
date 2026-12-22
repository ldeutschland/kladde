import { downloadFile } from "../files/attachments";
import { reportedSave } from "../files/download";
import type { ViewerProps } from "./viewing";
import { EditActions, ViewActions } from "./ViewerControls";

interface SessionState {
  editing: boolean;
  history: {
    changed: boolean;
    canRedo: boolean;
    undo: () => void;
    redo: () => void;
  };
  leave: () => Promise<unknown>;
}

export function ViewerEnd({
  viewer,
  session,
  saving,
  savable,
  editable,
  edit,
  save,
  find,
}: {
  viewer: ViewerProps;
  session: SessionState;
  saving: boolean;
  savable: boolean;
  editable: boolean;
  edit: () => void;
  save: (copy: boolean) => Promise<void>;
  find: () => void;
}) {
  const { book, entry, target, t } = viewer;
  const { history } = session;

  if (session.editing)
    return (
      <EditActions
        t={t}
        copyable={!viewer.mobile && !viewer.newVersion}
        saving={saving}
        changed={history.changed}
        savable={savable && history.changed}
        canRedo={history.canRedo}
        undo={history.undo}
        redo={history.redo}
        cancel={() => void session.leave()}
        save={(copy) => void save(copy)}
      />
    );

  return (
    <ViewActions
      t={t}
      editable={editable}
      edit={edit}
      find={find}
      download={() =>
        void reportedSave(
          () => downloadFile(book, entry, target.url, target.name),
          t,
          viewer.notify,
        )
      }
    />
  );
}
