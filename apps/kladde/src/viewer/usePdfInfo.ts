import { useEffect, useState } from "react";
import { fileWait, patientDelay, type FileWait } from "../files/attachments";
import { pdfInfo, type PdfInfo, type PdfSource } from "./pdfPages";

export function usePdfInfo({ space, doc, file }: PdfSource) {
  const [info, setInfo] = useState<PdfInfo | null>();
  const [waiting, setWaiting] = useState<FileWait | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let current = true;
    let retry: ReturnType<typeof setTimeout> | undefined;

    pdfInfo({ space, doc, file })
      .then((found) => {
        if (!current) return;
        setWaiting(null);
        setInfo(found);
      })
      .catch((problem) => {
        if (!current) return;
        const delay = patientDelay(problem, attempt);

        if (delay === null) {
          setWaiting(null);
          setInfo(null);

          return;
        }

        setWaiting(fileWait(problem));
        retry = setTimeout(() => setAttempt(attempt + 1), delay);
      });

    return () => {
      current = false;
      clearTimeout(retry);
    };
  }, [space, doc, file, attempt]);

  useEffect(() => {
    if (waiting !== "offline") return;
    const back = () => setAttempt((count) => count + 1);

    window.addEventListener("online", back);

    return () => window.removeEventListener("online", back);
  }, [waiting]);

  return { info, waiting };
}
