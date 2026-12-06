import type { DeviceKind, FileState, Revision } from "./revisions";

export interface VersionRow {
  revision: Revision;
  current: boolean;
  head: boolean;
  restorable: boolean;
  deletable: boolean;
}

export interface VersionGroups {
  kept: VersionRow[];
  dropped: VersionRow[];
}

const DEVICE_NAMES: Record<DeviceKind, string> = {
  mac: "Mac",
  iphone: "iPhone",
  ipad: "iPad",
  web: "Web",
};

export function deviceName(kind: DeviceKind | null) {
  return kind ? DEVICE_NAMES[kind] : null;
}

export function lineage(revisions: Revision[], start: string) {
  const byId = new Map(revisions.map((revision) => [revision.id, revision]));
  const found: string[] = [];
  let step = byId.get(start);

  while (step && !found.includes(step.id)) {
    found.push(step.id);
    step = step.base ? byId.get(step.base) : undefined;
  }

  return found;
}

function deletable(state: FileState, listed: string | null, id: string) {
  const guarded = new Set([...state.heads, ...(listed ? [listed] : [])]);

  return (
    state.heads.length > 0 &&
    lineage(state.revisions, id).every((step) => !guarded.has(step))
  );
}

export function versionRows(
  state: FileState,
  listed: string | null,
): VersionGroups {
  const rows = state.revisions.map((revision) => ({
    revision,
    current: state.current?.id === revision.id,
    head: state.heads.includes(revision.id),
    restorable: state.current?.id !== revision.id,
    deletable: deletable(state, listed, revision.id),
  }));

  return {
    kept: rows.filter((row) => !row.revision.dropped),
    dropped: rows.filter((row) => row.revision.dropped),
  };
}
