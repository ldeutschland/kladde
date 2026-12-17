import { linkedBlock, linkedPage, webLink } from "../notebook/links";
import { command } from "../platform/native";
import { requestDriveItem } from "../drive/driveSteps";
import { driveTarget } from "./driveLinks";
import type { PageLinkContext } from "./pageLinkSpec";

export type LinkOpener = Required<
  Pick<PageLinkContext, "book" | "t" | "open" | "notify">
> &
  Pick<PageLinkContext, "openBlock">;

export function opensLinks(
  context: PageLinkContext | undefined,
): context is LinkOpener {
  return !!context?.open && !!context.notify;
}

function openDriveItem(opener: LinkOpener, id: string) {
  const target = driveTarget(id);

  if (!target) return false;
  if (target.trashed) opener.notify(opener.t("pageTrashed"));
  else requestDriveItem(id);

  return true;
}

function openPage(
  opener: LinkOpener,
  id: string,
  block: string,
  inNewTab: boolean,
) {
  const { book, t, notify } = opener;
  const page = book.pages.get(id);

  if (!page && openDriveItem(opener, id)) return;
  if (!page || page.kind === "chat") return notify(t("pageUnavailable"));
  if (page.archived) return notify(t("pageTrashed"));
  if (block && opener.openBlock) opener.openBlock(id, block, inNewTab);
  else opener.open(id, inNewTab);
}

function openAddress(opener: LinkOpener, address: string) {
  void command("open_web_source", { address }).catch(() =>
    opener.notify(opener.t("linkFailed")),
  );
}

export function openLink(opener: LinkOpener, href: string, inNewTab = false) {
  const page = linkedPage(href);

  if (page) return openPage(opener, page, "", inNewTab);
  const anchored = linkedBlock(href);

  if (anchored)
    return openPage(opener, anchored.page, anchored.block, inNewTab);
  const address = webLink(href);

  if (address) openAddress(opener, address);
}
