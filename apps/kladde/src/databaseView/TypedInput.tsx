import { useRef, type InputHTMLAttributes } from "react";
import { useOnLeave } from "../ui/useOnLeave";

export function TypedInput({
  save,
  ...input
}: InputHTMLAttributes<HTMLInputElement> & { save: (text: string) => void }) {
  const typed = useRef<string | null>(null);
  const commit = () => {
    const text = typed.current;

    typed.current = null;
    if (text !== null) save(text);
  };

  useOnLeave(commit);

  return (
    <input
      {...input}
      onChange={(e) => {
        typed.current = e.target.value;
      }}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
      }}
    />
  );
}
