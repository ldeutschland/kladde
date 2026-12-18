const UNITS = ["byte", "kilobyte", "megabyte", "gigabyte", "terabyte"];
const STEP = 1000;

export function formatBytes(bytes: number, lang: string) {
  let value = Math.max(0, bytes);
  let unit = 0;

  while (value >= STEP && unit < UNITS.length - 1) {
    value /= STEP;
    unit += 1;
  }

  return new Intl.NumberFormat(lang, {
    style: "unit",
    unit: UNITS[unit],
    unitDisplay: "short",
    maximumFractionDigits: unit < 2 ? 0 : 1,
  }).format(value);
}

export function formatDate(time: number, lang: string) {
  if (!time) return "";

  return new Intl.DateTimeFormat(lang, {
    dateStyle: "medium",
    timeStyle: "short",
  }).format(time);
}

const MINUTE = 60;
const HOUR = 3600;

function durationUnit(seconds: number): [number, string] {
  if (seconds < MINUTE) return [Math.max(1, Math.ceil(seconds)), "second"];
  if (seconds < HOUR) return [Math.ceil(seconds / MINUTE), "minute"];

  return [Math.round((seconds / HOUR) * 10) / 10, "hour"];
}

export function formatDuration(seconds: number, lang: string) {
  const [value, unit] = durationUnit(seconds);

  return new Intl.NumberFormat(lang, {
    style: "unit",
    unit,
    unitDisplay: "short",
    maximumFractionDigits: 1,
  }).format(value);
}

const DAY_MS = 86_400_000;

function startOfDay(time: number) {
  const day = new Date(time);

  day.setHours(0, 0, 0, 0);

  return day.getTime();
}

function capitalized(text: string, lang: string) {
  return text.charAt(0).toLocaleUpperCase(lang) + text.slice(1);
}

export function relativeDay(time: number, now: number, lang: string) {
  if (!time) return "";
  const days = Math.round((startOfDay(now) - startOfDay(time)) / DAY_MS);

  if (days >= 0 && days <= 1)
    return capitalized(
      new Intl.RelativeTimeFormat(lang, { numeric: "auto" }).format(
        -days,
        "day",
      ),
      lang,
    );

  return new Intl.DateTimeFormat(lang, { dateStyle: "short" }).format(time);
}
