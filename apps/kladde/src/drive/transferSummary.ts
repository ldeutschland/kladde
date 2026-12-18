import {
  MAX_SECONDS_LEFT,
  transferKey,
  type Overview,
  type Paces,
} from "../files/transferPace";

export function overallShare(overview: Overview) {
  if (!overview.total) return 0;

  return Math.min(1, overview.done / overview.total);
}

export function overallSpeed(overview: Overview, paces: Paces) {
  return overview.files.reduce((sum, file) => {
    const pace = paces.get(transferKey(file));

    return pace && !pace.stalled ? sum + pace.speed : sum;
  }, 0);
}

export function overallSecondsLeft(overview: Overview, paces: Paces) {
  const speed = overallSpeed(overview, paces);

  if (!speed || overview.paused || overview.done >= overview.total) return null;
  const left = Math.ceil((overview.total - overview.done) / speed);

  return left > MAX_SECONDS_LEFT ? null : left;
}
