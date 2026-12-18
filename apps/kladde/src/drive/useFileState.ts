import { useEffect, useState } from "react";
import type { Entry, Notebook } from "../notebook/notebook";
import { fileState, type FileState } from "./revisions";

export interface LoadedFile {
  entry: Entry;
  state: FileState;
}

export function useFileState(drive: Notebook, id: string) {
  const [loaded, setLoaded] = useState<LoadedFile | null>(null);

  useEffect(() => {
    let live = true;
    let stop = () => {};

    drive.load(id).then(
      (entry) => {
        if (!live) return;
        const files = entry.doc.getMap("files");
        const update = () =>
          live && setLoaded({ entry, state: fileState(entry) });

        files.observe(update);
        stop = () => files.unobserve(update);
        update();
      },
      () => live && setLoaded(null),
    );

    return () => {
      live = false;
      stop();
    };
  }, [drive, id]);

  return loaded;
}
