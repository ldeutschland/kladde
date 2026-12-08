import { useState } from "react";
import type { Word } from "../locale/locale";
import type { ViewerProps } from "./viewing";

export interface SavedEdit {
  url: string;
  name: string;
  page?: number;
}

function savedNote(props: ViewerProps, copy: boolean): Word {
  if (props.newVersion) return "editVersionSaved";

  return copy ? "editCopied" : "editSaved";
}

export function useEditSave(
  props: ViewerProps,
  write: (copy: boolean) => Promise<SavedEdit>,
) {
  const { t, notify } = props;
  const [saving, setSaving] = useState(false);

  async function save(copy: boolean) {
    setSaving(true);

    try {
      const saved = await write(copy);

      if (!props.place(saved.url, saved.name, copy, saved.page))
        throw Error(t("blockMissing"));
      notify(t(savedNote(props, copy)));
    } catch (problem) {
      notify(t("editFailed").replace("{error}", String(problem)));
      setSaving(false);
    }
  }

  return { saving, save };
}
