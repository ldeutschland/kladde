import { useEffect, useRef } from "react";

export function useOnLeave(finish: () => void) {
  const latest = useRef(finish);

  useEffect(() => {
    latest.current = finish;
  });
  useEffect(() => () => latest.current(), []);
}
