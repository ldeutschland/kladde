import { secondsLeft, type Overview, type Pace } from "../files/transferPace";

export function overallShare(overview: Overview) {
  if (!overview.total) return 0;

  return Math.min(1, overview.done / overview.total);
}

export function overallSpeed(overview: Overview, pace: Pace | undefined) {
  if (overview.paused || !pace || pace.stalled) return 0;

  return pace.speed;
}

export function overallSecondsLeft(overview: Overview, pace: Pace | undefined) {
  if (!overallSpeed(overview, pace)) return null;

  return secondsLeft(overview, pace);
}
