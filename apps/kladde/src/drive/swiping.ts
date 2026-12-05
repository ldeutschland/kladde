export const ACTION_WIDTH = 80;
export const LOCK_DISTANCE = 10;
export const EDGE_GUARD = 24;

export interface Reach {
  leading: number;
  trailing: number;
}

export type Lock = "horizontal" | "vertical" | null;

export function locked(dx: number, dy: number): Lock {
  if (Math.abs(dx) > LOCK_DISTANCE && Math.abs(dx) > Math.abs(dy))
    return "horizontal";
  if (Math.abs(dy) > LOCK_DISTANCE) return "vertical";

  return null;
}

export function dragged(offset: number, reach: Reach) {
  return Math.min(reach.leading, Math.max(-reach.trailing, offset));
}

export function resting(offset: number, reach: Reach) {
  if (reach.leading && offset > reach.leading / 2) return reach.leading;
  if (reach.trailing && offset < -reach.trailing / 2) return -reach.trailing;

  return 0;
}
