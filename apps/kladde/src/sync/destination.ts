export type Destination = "icloud" | "server";

let wanted: Destination | null = null;

export function preferDestination(next: Destination) {
  wanted = next;
}

export function takeDestination(): Destination | null {
  const next = wanted;

  wanted = null;

  return next;
}
