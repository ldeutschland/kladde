import { useLayoutEffect, useMemo, type RefObject } from "react";

const MENU_AREA = "menuarea";

function createMenuArea() {
  const area = document.createElement("div");

  area.className = MENU_AREA;

  return area;
}

export function useMenuArea(
  section: RefObject<HTMLElement | null>,
  mobile: boolean,
) {
  const area = useMemo(() => (mobile ? createMenuArea() : null), [mobile]);

  useLayoutEffect(() => {
    if (!area) return;
    section.current?.append(area);

    return () => area.remove();
  }, [area, section]);

  return useMemo(() => (area ? { default: area } : undefined), [area]);
}
