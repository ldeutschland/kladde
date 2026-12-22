import { useRef, useState, type MouseEvent } from "react";
import type { Modal, Popup, PopupKind, RowPeek } from "./types";

const NOTING: Modal[] = ["capture", "voice"];
const CAPTURING: Modal[] = [...NOTING, "record"];

interface ShownModal {
  modal: Modal;
  parent: Modal;
}

export function useOverlays(initialSync: boolean) {
  const [shown, setShown] = useState<ShownModal>({
      modal: initialSync ? "sync" : null,
      parent: null,
    }),
    [popup, setPopup] = useState<Popup>(null),
    [moving, setMoving] = useState<string | null>(null),
    [row, setRow] = useState<RowPeek>(null),
    [photo, setPhoto] = useState<File>();
  const latest = useRef<Modal>(null);

  latest.current = shown.modal;

  function showSheet(kind: PopupKind, target: string) {
    setPopup({
      kind,
      id: target,
      anchor: new DOMRect(0, innerHeight, innerWidth, 0),
    });
  }

  function showPopup(
    kind: PopupKind,
    target: string,
    e: MouseEvent<HTMLElement>,
  ) {
    setPopup({
      kind,
      id: target,
      anchor: e.currentTarget.getBoundingClientRect(),
    });
  }

  const pageMenu = (target: string) => (e: MouseEvent<HTMLElement>) => {
    e.preventDefault();
    setPopup({
      kind: "page",
      id: target,
      anchor: new DOMRect(e.clientX, e.clientY, 0, 0),
    });
  };

  function setModal(modal: Modal) {
    setShown({ modal, parent: null });
  }

  function startCapture(modal: "capture" | "voice") {
    setShown((current) =>
      CAPTURING.includes(current.modal) ? current : { modal, parent: null },
    );
  }

  function showFrom(parent: Modal, modal: Modal) {
    setShown({ modal, parent });
  }

  function leavePage() {
    setShown((current) =>
      NOTING.includes(current.modal) ? current : { modal: null, parent: null },
    );
    setPopup(null);
    setRow(null);
  }

  function closeCapture() {
    setModal(null);
    setPhoto(undefined);
  }

  return {
    modal: shown.modal,
    parent: shown.parent,
    setModal,
    startCapture,
    leavePage,
    recording: () => latest.current === "record",
    showFrom,
    popup,
    setPopup,
    moving,
    setMoving,
    row,
    setRow,
    photo,
    setPhoto,
    showSheet,
    showPopup,
    pageMenu,
    closeCapture,
  };
}

export type Overlays = ReturnType<typeof useOverlays>;
