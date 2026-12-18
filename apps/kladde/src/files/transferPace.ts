export type Direction = "up" | "down";

export interface FileTransfer {
  space: string;
  doc: string;
  direction: Direction;
  done: number;
  total: number;
}

export type TransferProblem = "full" | "files" | "network" | "device";

const PROBLEMS: readonly TransferProblem[] = [
  "full",
  "files",
  "network",
  "device",
];

export interface Overview {
  files: FileTransfer[];
  more: number;
  done: number;
  total: number;
  paused: boolean;
  problem: TransferProblem | null;
}

export interface Pace {
  at: number;
  done: number;
  speed: number;
  stalled: boolean;
}

export type Paces = ReadonlyMap<string, Pace>;

export const NO_TRANSFERS: Overview = {
  files: [],
  more: 0,
  done: 0,
  total: 0,
  paused: false,
  problem: null,
};

export const MAX_SECONDS_LEFT = 7 * 86_400;

const MAX_FILES = 200;
const SMOOTHING = 0.3;
const STALL_MS = 5000;
const ID = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;

function count(value: unknown) {
  return Number.isSafeInteger(value) && (value as number) >= 0
    ? (value as number)
    : null;
}

function isId(value: unknown): value is string {
  return typeof value === "string" && ID.test(value);
}

function checkedFile(value: unknown): FileTransfer | null {
  if (!value || typeof value !== "object") return null;
  const { space, doc, direction, done, total } = value as Record<
    string,
    unknown
  >;
  const sent = count(done);
  const size = count(total);

  if (!isId(space) || !isId(doc)) return null;
  if (direction !== "up" && direction !== "down") return null;
  if (sent === null || size === null || sent > size) return null;

  return { space, doc, direction, done: sent, total: size };
}

export function checkedOverview(value: unknown): Overview {
  if (!value || typeof value !== "object") return NO_TRANSFERS;
  const raw = value as Record<string, unknown>;
  const files = Array.isArray(raw.files)
    ? raw.files.slice(0, MAX_FILES).flatMap((file) => checkedFile(file) ?? [])
    : [];

  return {
    files,
    more: count(raw.more) ?? 0,
    done: count(raw.done) ?? 0,
    total: count(raw.total) ?? 0,
    paused: raw.paused === true,
    problem: PROBLEMS.find((problem) => problem === raw.problem) ?? null,
  };
}

export function transferKey(file: FileTransfer) {
  return [file.direction, file.space, file.doc].join(":");
}

function startedPace(done: number, now: number): Pace {
  return { at: now, done, speed: 0, stalled: false };
}

function idlePace(last: Pace, now: number): Pace {
  if (last.stalled || now - last.at <= STALL_MS) return last;

  return { ...last, speed: 0, stalled: true };
}

export function nextPace(
  last: Pace | undefined,
  done: number,
  now: number,
): Pace {
  if (!last || done < last.done) return startedPace(done, now);
  if (done === last.done) return idlePace(last, now);
  if (last.stalled || now - last.at > STALL_MS) return startedPace(done, now);
  const seconds = (now - last.at) / 1000;

  if (seconds <= 0) return last;
  const current = (done - last.done) / seconds;
  const speed = last.speed
    ? last.speed + SMOOTHING * (current - last.speed)
    : current;

  return { at: now, done, speed, stalled: false };
}

export function paced(
  previous: Paces,
  files: FileTransfer[],
  now: number,
): Paces {
  return new Map(
    files.map((file) => {
      const key = transferKey(file);

      return [key, nextPace(previous.get(key), file.done, now)];
    }),
  );
}

export function samePaces(before: Paces, after: Paces) {
  return (
    before.size === after.size &&
    [...after].every(([key, pace]) => before.get(key) === pace)
  );
}

export function secondsLeft(
  amount: Pick<FileTransfer, "done" | "total">,
  pace: Pace | undefined,
) {
  if (!pace?.speed || amount.done >= amount.total) return null;
  const left = Math.ceil((amount.total - amount.done) / pace.speed);

  return left > MAX_SECONDS_LEFT ? null : left;
}
