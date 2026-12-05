import type { DragEvent } from "react";
import { FILE_ID } from "../files/attachments";

export const DRIVE_DRAG = "application/x-kladde-drive";
const MAX_DRAGGED = 10_000;

export function carriesDrive(e: DragEvent) {
  return Array.from(e.dataTransfer?.types ?? []).includes(DRIVE_DRAG);
}

export function startDriveDrag(e: DragEvent, ids: string[]) {
  e.dataTransfer.setData(DRIVE_DRAG, JSON.stringify(ids));
  e.dataTransfer.effectAllowed = "move";
}

export function draggedIds(e: DragEvent): string[] {
  try {
    const value: unknown = JSON.parse(e.dataTransfer.getData(DRIVE_DRAG));

    if (!Array.isArray(value) || value.length > MAX_DRAGGED) return [];

    return value.filter(
      (id): id is string => typeof id === "string" && FILE_ID.test(id),
    );
  } catch {
    return [];
  }
}
