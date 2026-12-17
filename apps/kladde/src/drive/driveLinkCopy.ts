import { FILE_ID } from "../files/attachments";
import { blockIdOf, pageIdOf, pageLink } from "../notebook/links";
import { command } from "../platform/native";

const MAX_LINKED = 50;
const MAX_TITLE = 2048;

export interface LinkedPage {
  id: string;
  space: string;
  title: string;
}

const ESCAPED: Record<string, string> = {
  "&": "&amp;",
  "<": "&lt;",
  ">": "&gt;",
  '"': "&quot;",
  "'": "&#39;",
};

export function escapedText(text: string) {
  return text.replace(/[&<>"']/g, (char) => ESCAPED[char]);
}

function anchorMarkup(href: string, name: string) {
  return `<a href="${href}">${escapedText(name)}</a>`;
}

export function linkMarkup(id: string, name: string) {
  if (!FILE_ID.test(id)) throw Error("Invalid link");

  return anchorMarkup(pageLink(id), name);
}

async function writeRich(href: string, name: string) {
  const html = new Blob([anchorMarkup(href, name)], { type: "text/html" });
  const text = new Blob([href], { type: "text/plain" });

  await navigator.clipboard.write([
    new ClipboardItem({ "text/html": html, "text/plain": text }),
  ]);
}

async function copyLink(href: string, name: string) {
  if (typeof ClipboardItem === "function")
    return writeRich(href, name).catch(() =>
      navigator.clipboard.writeText(href),
    );

  await navigator.clipboard.writeText(href);
}

export async function copyDriveLink(id: string, name: string) {
  if (!FILE_ID.test(id)) throw Error("Invalid link");
  await copyLink(pageLink(id), name);
}

export async function copyPageLink(page: string, block: string, name: string) {
  const id = pageIdOf(page);

  if (!id || !blockIdOf(block)) throw Error("Invalid link");
  await copyLink(pageLink(id, block), name);
}

function checkedLink(value: unknown): LinkedPage | null {
  if (!value || typeof value !== "object") return null;
  const { id, space, title } = value as Record<string, unknown>;

  if (typeof id !== "string" || !FILE_ID.test(id)) return null;
  if (typeof space !== "string" || !FILE_ID.test(space)) return null;
  if (typeof title !== "string" || title.length > MAX_TITLE) return null;

  return { id, space, title };
}

export function checkedLinks(value: unknown) {
  if (!Array.isArray(value)) return [];

  return value.slice(0, MAX_LINKED).flatMap((one) => checkedLink(one) ?? []);
}

export async function linkedIn(space: string, doc: string) {
  return checkedLinks(
    await command<unknown>("drive_linked_in", { space, doc }),
  );
}
