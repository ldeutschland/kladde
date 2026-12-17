const DAY = /^\d{4}-\d{2}-\d{2}$/;
const DAY_MS = 86_400_000;
const MINUTE_MS = 60_000;
const NAMED_DAYS = 1;

export interface DayChipOptions {
  lang: string;
  label: string;
  change?: (day: string) => void;
}

export function dayOf(value: string) {
  if (!DAY.test(value)) return null;
  const time = Date.parse(value + "T00:00:00Z");

  if (Number.isNaN(time)) return null;

  return new Date(time).toISOString().slice(0, 10) === value ? value : null;
}

export function localDay(offsetDays = 0) {
  const date = new Date();

  date.setDate(date.getDate() + offsetDays);

  return new Date(date.getTime() - date.getTimezoneOffset() * MINUTE_MS)
    .toISOString()
    .slice(0, 10);
}

function daysFromToday(day: string) {
  const distance =
    Date.parse(day + "T00:00:00Z") - Date.parse(localDay() + "T00:00:00Z");

  return Math.round(distance / DAY_MS);
}

export function fullDay(day: string, lang: string) {
  return new Intl.DateTimeFormat(lang, {
    dateStyle: "long",
    timeZone: "UTC",
  }).format(new Date(day + "T00:00:00Z"));
}

function dayLabel(day: string, lang: string) {
  const distance = daysFromToday(day);

  if (Math.abs(distance) > NAMED_DAYS) return fullDay(day, lang);

  return new Intl.RelativeTimeFormat(lang, { numeric: "auto" }).format(
    distance,
    "day",
  );
}

function timing(day: string) {
  const distance = daysFromToday(day);

  if (distance === 0) return "today";

  return distance < 0 ? "past" : "future";
}

function span(className: string) {
  const element = document.createElement("span");

  element.className = className;

  return element;
}

function openPicker(field: HTMLInputElement) {
  try {
    field.showPicker();
  } catch {
    field.focus();
  }
}

function dayField(day: string, options: Required<DayChipOptions>) {
  const field = document.createElement("input");

  field.type = "date";
  field.className = "datechipfield";
  field.value = day;
  field.tabIndex = -1;
  field.setAttribute("aria-label", options.label);
  field.addEventListener("click", () => openPicker(field));
  field.addEventListener("change", () => {
    const chosen = dayOf(field.value);

    if (chosen && chosen !== day) options.change(chosen);
  });

  return field;
}

export function renderDay(day: string, options: DayChipOptions) {
  const chip = span("datechip");
  const icon = span("datechipicon");
  const text = span("datechiptext");
  const show = () => {
    text.textContent = dayLabel(day, options.lang);
    chip.dataset.when = timing(day);
  };

  icon.setAttribute("aria-hidden", "true");
  chip.title = fullDay(day, options.lang);
  chip.append(icon, text);
  if (options.change)
    chip.append(dayField(day, { ...options, change: options.change }));
  show();

  return { dom: chip, show };
}

export function exportDay(day: string, lang: string) {
  const time = document.createElement("time");

  time.setAttribute("datetime", day);
  time.textContent = fullDay(day, lang);

  return { dom: time };
}
