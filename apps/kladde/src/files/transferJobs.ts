import type { Direction } from "./transferPace";

export type JobState = "queued" | "paused" | "failed";

export type JobHold = "network" | "wifi" | "device" | "power" | "processing";

export interface TransferJob {
  space: string;
  doc: string;
  direction: Direction;
  state: JobState;
  priority: 1 | 2;
  error: string | null;
  hold: JobHold | null;
}

export interface JobList {
  jobs: TransferJob[];
  more: number;
}

export const NO_JOBS: JobList = { jobs: [], more: 0 };

const MAX_JOBS = 200;
const MAX_ERROR = 200;
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const STATES: readonly JobState[] = ["queued", "paused", "failed"];
const HOLDS: readonly JobHold[] = [
  "network",
  "wifi",
  "device",
  "power",
  "processing",
];

function isId(value: unknown): value is string {
  return typeof value === "string" && ID.test(value);
}

function oneOf<V extends string>(value: unknown, allowed: readonly V[]) {
  return allowed.find((item) => item === value) ?? null;
}

function checkedError(value: unknown) {
  return typeof value === "string" ? value.slice(0, MAX_ERROR) : null;
}

function checkedJob(value: unknown): TransferJob | null {
  if (!value || typeof value !== "object") return null;
  const raw = value as Record<string, unknown>;
  const state = oneOf(raw.state, STATES);
  const direction = oneOf<Direction>(raw.direction, ["up", "down"]);
  const priority =
    raw.priority === 1 || raw.priority === 2 ? raw.priority : null;

  if (!isId(raw.space) || !isId(raw.doc)) return null;
  if (!state || !direction || !priority) return null;

  return {
    space: raw.space,
    doc: raw.doc,
    direction,
    state,
    priority,
    error: checkedError(raw.error),
    hold: oneOf(raw.hold, HOLDS),
  };
}

export function checkedJobs(value: unknown): JobList {
  if (!value || typeof value !== "object") return NO_JOBS;
  const raw = value as Record<string, unknown>;
  const jobs = Array.isArray(raw.jobs)
    ? raw.jobs.slice(0, MAX_JOBS).flatMap((job) => checkedJob(job) ?? [])
    : [];
  const more = Number.isSafeInteger(raw.more)
    ? Math.max(0, raw.more as number)
    : 0;

  return { jobs, more };
}

export function jobKey(job: Pick<TransferJob, "direction" | "space" | "doc">) {
  return [job.direction, job.space, job.doc].join(":");
}
