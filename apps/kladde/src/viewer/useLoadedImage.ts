import { useEffect, useState } from "react";
import { localFile, type FileWait } from "../files/attachments";
import type { ViewerProps } from "./viewing";

export function useLoadedImage(props: ViewerProps) {
  const { book, entry, target } = props;
  const [image, setImage] = useState<{
    element: HTMLImageElement;
    url: string;
  } | null>();
  const [waiting, setWaiting] = useState<FileWait | null>(null);

  useEffect(() => {
    let current = true,
      made = "";
    const waited = (wait: FileWait | null) => current && setWaiting(wait);

    void localFile(book, entry, target.url, waited)
      .then(async (url) => {
        made = url;
        if (!url) throw Error("Unavailable");
        const element = new Image();

        element.src = url;
        await element.decode();
        if (current) setImage({ element, url });
      })
      .catch(() => current && setImage(null))
      .finally(() => current && setWaiting(null));

    return () => {
      current = false;
      if (made) URL.revokeObjectURL(made);
    };
  }, [book, entry, target.url]);

  return { image, waiting };
}
