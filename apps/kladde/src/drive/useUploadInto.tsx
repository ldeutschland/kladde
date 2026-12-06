import { useRef } from "react";
import type { NativePick } from "./nativePicking";

export const PHOTO_TYPES = "image/*,video/*";

export function useUploadInto(
  picked: (files: File[], target: string | null) => void,
  native: NativePick | null,
  accept?: string,
) {
  const input = useRef<HTMLInputElement | null>(null);
  const target = useRef<string | null>(null);

  return {
    open: (folder: string | null) => {
      if (native) return native(folder);
      target.current = folder;
      input.current?.click();
    },
    input: (
      <input
        ref={input}
        type="file"
        accept={accept}
        multiple
        className="hidden"
        tabIndex={-1}
        aria-hidden="true"
        onChange={(e) => {
          picked(Array.from(e.currentTarget.files ?? []), target.current);
          e.currentTarget.value = "";
        }}
      />
    ),
  };
}
