import { useEffect, useState, type KeyboardEvent } from "react";

interface HeldEnter {
  query: string;
  field: HTMLInputElement;
  metaKey: boolean;
  ctrlKey: boolean;
}

export function useSettledEnter(query: string, settled: boolean) {
  const [held, setHeld] = useState<HeldEnter | null>(null);

  useEffect(() => {
    if (!held) return;
    const { field, metaKey, ctrlKey } = held;
    const current = held.query === query;

    if (current && !settled) return;
    setHeld(null);
    if (!current) return;
    field.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        bubbles: true,
        metaKey,
        ctrlKey,
      }),
    );
  }, [held, query, settled]);

  return (e: KeyboardEvent<HTMLElement>) => {
    if (settled || e.key !== "Enter" || e.nativeEvent.isComposing) return false;
    if (!(e.target instanceof HTMLInputElement)) return false;
    e.preventDefault();
    const { metaKey, ctrlKey } = e;

    setHeld({ query, field: e.target, metaKey, ctrlKey });

    return true;
  };
}
