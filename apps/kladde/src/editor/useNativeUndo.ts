import { useEffect, type RefObject } from "react";
import type { BlockNoteEditor } from "@blocknote/core";

const HISTORY_INPUTS = ["historyUndo", "historyRedo"];

export function useNativeUndo(
  editor: BlockNoteEditor,
  section: RefObject<HTMLElement | null>,
) {
  useEffect(() => {
    const area = section.current;
    let scheduled = 0;

    function redirect(event: InputEvent) {
      if (!HISTORY_INPUTS.includes(event.inputType)) return;
      if (event.target !== editor.domElement) return;
      const undoing = event.inputType === "historyUndo";

      event.preventDefault();
      clearTimeout(scheduled);

      scheduled = window.setTimeout(() =>
        undoing ? editor.undo() : editor.redo(),
      );
    }

    area?.addEventListener("beforeinput", redirect, true);

    return () => {
      clearTimeout(scheduled);
      area?.removeEventListener("beforeinput", redirect, true);
    };
  }, [editor, section]);
}
