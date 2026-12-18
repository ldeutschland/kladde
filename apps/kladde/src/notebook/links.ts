const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const BLOCK = "[A-Za-z0-9_-]{1,64}";
const PAGE_ID = new RegExp(`^${UUID}$`, "i");
const BLOCK_ID = new RegExp(`^${BLOCK}$`);
const PAGE_LINK = new RegExp(`^kladde:(?:\\/\\/)?(${UUID})\\/?$`, "i");
const BLOCK_LINK = new RegExp(
  `^kladde:(?:\\/\\/)?(${UUID})\\/?#(${BLOCK})$`,
  "i",
);
const WEB_LINK = /^(?:https?:\/\/[^\s]+|mailto:[^\s]+)$/i;
const STORABLE_PAGE_LINKS =
  /kladde:([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12})/g;
const MAX_STORED_LINKS = 4096;

export function pageLink(id: string, block = "") {
  return "kladde:" + id + (block ? "#" + block : "");
}

export function linkedPage(href: string) {
  return PAGE_LINK.exec(href.trim())?.[1].toLowerCase() ?? null;
}

export function linkedBlock(href: string) {
  const [, page, block] = BLOCK_LINK.exec(href.trim()) ?? [];

  return page && block ? { page: page.toLowerCase(), block } : null;
}

export function blockIdOf(value: string) {
  return BLOCK_ID.test(value) ? value : "";
}

export function pageIdOf(value: string) {
  return PAGE_ID.test(value) ? value.toLowerCase() : null;
}

export function pagesLinkedIn(text: string) {
  const ids = Array.from(text.matchAll(STORABLE_PAGE_LINKS), (m) => m[1]);

  return [...new Set(ids)].slice(0, MAX_STORED_LINKS);
}

export function webLink(href: string) {
  const address = href.trim();

  return WEB_LINK.test(address) ? address : null;
}

export function isValidLink(href: string) {
  return (
    linkedPage(href) !== null ||
    linkedBlock(href) !== null ||
    webLink(href) !== null
  );
}
