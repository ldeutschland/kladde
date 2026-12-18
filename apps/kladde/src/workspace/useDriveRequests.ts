import { useEffect, useRef } from "react";
import { watchDriveRequests } from "../drive/driveSteps";

export function useDriveRequests(open: (id: string) => void) {
  const latest = useRef(open);

  latest.current = open;
  useEffect(() => watchDriveRequests((id) => latest.current(id)), []);
}
