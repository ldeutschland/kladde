import { useEffect, useRef, type RefObject } from "react";

export function useFocusOnArrival(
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
