import { invoke, isTauri } from "@tauri-apps/api/core";

const LIGHT = "light";
const SCHEMED = ".bn-root[data-color-scheme]";

function showInLight() {
  const root = document.documentElement;
  const theme = root.dataset.theme;
  const schemed = Array.from(
    document.querySelectorAll<HTMLElement>(SCHEMED),
    (element) => ({ element, scheme: element.dataset.colorScheme }),
  );

  root.dataset.theme = LIGHT;
  for (const { element } of schemed) element.dataset.colorScheme = LIGHT;

  return () => {
    if (theme === undefined) delete root.dataset.theme;
    else root.dataset.theme = theme;
    for (const { element, scheme } of schemed)
      element.dataset.colorScheme = scheme;
  };
}

export function printInLight() {
  let restore: (() => void) | null = null;
  const before = () => {
    restore ??= showInLight();
  };
  const after = () => {
    restore?.();
    restore = null;
  };

  window.addEventListener("beforeprint", before);
  window.addEventListener("afterprint", after);

  return () => {
    window.removeEventListener("beforeprint", before);
    window.removeEventListener("afterprint", after);
    after();
  };
}

export async function printPage() {
  if (isTauri()) await invoke("print_page");
  else window.print();
}
