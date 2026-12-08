import { useEffect, useState } from "react";
import { useAsk } from "../ui/dialog";
import { useUndo } from "./useUndo";
import type { ViewerProps } from "./viewing";

export function useEditSession<S>(initial: S, props: ViewerProps) {
  const { t, close, editingChanged } = props;
  const history = useUndo(initial);
  const [editing, setEditing] = useState(!!props.target.edit);
  const [ask, asking] = useAsk(t);

  useEffect(() => editingChanged?.(editing), [editing, editingChanged]);

  async function mayDiscard() {
    if (!editing || !history.changed) return true;
    const answer = await ask(t("discardChanges"), undefined, {
      action: t("discard"),
      danger: true,
    });

    return answer !== null;
  }

  return {
    history,
    editing,
    asking,
    start(value: S) {
      history.reset(value);
      setEditing(true);
    },
    async leave() {
      if (await mayDiscard()) setEditing(false);
    },
    async requestClose() {
      if (await mayDiscard()) close();
    },
  };
}
