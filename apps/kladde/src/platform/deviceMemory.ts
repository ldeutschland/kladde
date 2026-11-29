const ENTRY_LIMIT = 500;
const KEY_LENGTH = 100;

type Remembered = string | number;

function isEntry(value: unknown): value is [string, unknown] {
  return (
    Array.isArray(value) &&
    value.length === 2 &&
    typeof value[0] === "string" &&
    value[0].length <= KEY_LENGTH
  );
}

function readEntries(store: string) {
  try {
    const parsed: unknown = JSON.parse(localStorage.getItem(store) ?? "[]");

    return new Map(Array.isArray(parsed) ? parsed.filter(isEntry) : []);
  } catch {
    return new Map<string, unknown>();
  }
}

export function recallOnDevice(store: string, key: string) {
  return readEntries(store).get(key);
}

export function rememberOnDevice(
  store: string,
  key: string,
  value: Remembered | null,
) {
  if (key.length > KEY_LENGTH) return;
  const entries = readEntries(store);

  entries.delete(key);
  if (value !== null) entries.set(key, value);

  try {
    localStorage.setItem(
      store,
      JSON.stringify(Array.from(entries).slice(-ENTRY_LIMIT)),
    );
  } catch {
    return;
  }
}
