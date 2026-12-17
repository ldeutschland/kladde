import {
  createInlineContentSpec,
  type CustomInlineContentConfig,
  type Props,
} from "@blocknote/core";
import type { Notebook, Page } from "../notebook/notebook";
import type { T } from "../locale/locale";
import {
  blockIdOf,
  linkedBlock,
  linkedPage,
  pageIdOf,
  pageLink,
} from "../notebook/links";
import { dayOf, exportDay, renderDay } from "./dateChip";
import { formatBytes } from "../drive/driveFormat";
import {
  driveTarget,
  warmDriveLinks,
  watchDriveLinks,
  type DriveLinkTarget,
} from "./driveLinks";

export interface PageLinkContext {
  book: Notebook;
  t: T;
  lang?: string;
  open?: (id: string, inNewTab?: boolean) => void;
  openBlock?: (id: string, block: string, inNewTab: boolean) => void;
  notify?: (text: string) => void;
  current?: string;
}

const IMAGE_ICON = "kladde-file:";
const UNNAMED = "↗";
const ANCHOR_PRIORITY = 60;
const DEFAULT_LANG = "de";
const contexts = new WeakMap<object, PageLinkContext>();
let hiddenLinks: ((id: string) => boolean) | null = null;

const pageLinkConfig = {
  type: "pageLink",
  propSchema: {
    page: { default: "" },
    block: { default: undefined, type: "string" },
  },
  content: "none",
} as const satisfies CustomInlineContentConfig;

type ReferenceProps = Props<typeof pageLinkConfig.propSchema>;

export function referenceTo(page: string) {
  return { type: "pageLink" as const, props: { page } as ReferenceProps };
}

export function setPageLinkContext(editor: object, context: PageLinkContext) {
  contexts.set(editor, context);
}

export function pageLinkContextOf(editor: object) {
  return contexts.get(editor);
}

function pageOf(context: PageLinkContext | undefined, id: string | null) {
  return id ? context?.book.pages.get(id) : undefined;
}

function labelOf(context: PageLinkContext | undefined, page: Page | undefined) {
  if (!context) return UNNAMED;
  if (!page) return context.t("pageMissing");

  return page.title || context.t("untitled");
}

function fileOf(
  context: PageLinkContext | undefined,
  page: Page | undefined,
  id: string | null,
) {
  if (page || !id || !context) return null;
  void warmDriveLinks();

  return driveTarget(id);
}

function linkLabel(context: PageLinkContext | undefined, id: string | null) {
  const page = pageOf(context, id);

  return fileOf(context, page, id)?.name ?? labelOf(context, page);
}

function emojiOf(page: Page | undefined) {
  return page?.icon && !page.icon.startsWith(IMAGE_ICON) ? page.icon : "";
}

function stateOf(page: Page | undefined) {
  if (!page) return "missing";

  return page.archived ? "trashed" : "listed";
}

function anchorTo(id: string | null, block?: string) {
  const anchor = document.createElement("a");

  if (id) anchor.setAttribute("href", pageLink(id, blockIdOf(block ?? "")));

  return anchor;
}

function span(className: string) {
  const element = document.createElement("span");

  element.className = className;

  return element;
}

function setText(element: HTMLElement, text: string) {
  if (element.textContent !== text) element.textContent = text;
}

function setData(element: HTMLElement, key: string, value: string) {
  if (element.dataset[key] !== value) element.dataset[key] = value;
}

interface Chip {
  anchor: HTMLAnchorElement;
  icon: HTMLElement;
  title: HTMLElement;
  size: HTMLElement;
}

function showFile(chip: Chip, file: DriveLinkTarget, lang: string) {
  setText(chip.icon, "");
  setText(chip.title, file.name);
  setText(chip.size, file.kind === "file" ? formatBytes(file.size, lang) : "");
  setData(chip.anchor, "kind", file.kind);
  setData(chip.anchor, "family", file.family);
  setData(chip.anchor, "state", file.trashed ? "trashed" : "listed");
}

function showPage(
  chip: Chip,
  context: PageLinkContext | undefined,
  page?: Page,
) {
  setText(chip.icon, emojiOf(page));
  setText(chip.title, labelOf(context, page));
  setText(chip.size, "");
  setData(chip.anchor, "kind", page?.kind === "database" ? "database" : "page");
  setData(chip.anchor, "family", "");
  setData(chip.anchor, "state", stateOf(page));
}

function chipFor(id: string | null, block?: string): Chip {
  const chip = {
    anchor: anchorTo(id, block),
    icon: span("pagelinkicon"),
    title: span("pagelinktitle"),
    size: span("pagelinksize"),
  };

  chip.anchor.className = "pagelink";
  chip.anchor.draggable = false;
  if (blockIdOf(block ?? "")) chip.anchor.dataset.anchored = "";
  chip.icon.setAttribute("aria-hidden", "true");
  chip.anchor.append(chip.icon, chip.title, chip.size);

  return chip;
}

interface Reference {
  page: string;
  block?: string;
}

interface Editing {
  isEditable: boolean;
}

function renderDayLink(
  day: string,
  editor: Editing,
  live: boolean,
  change: (day: string) => void,
) {
  const context = contexts.get(editor);
  const chip = renderDay(day, {
    lang: context?.lang ?? DEFAULT_LANG,
    label: context?.t("date") ?? "",
    change: live && editor.isEditable ? change : undefined,
  });

  if (!live || !context) return { dom: chip.dom };

  return { dom: chip.dom, destroy: context.book.subscribe(chip.show) };
}

function renderPageLink(props: Reference, editor: object, live: boolean) {
  const id = pageIdOf(props.page);
  const context = contexts.get(editor);
  const chip = chipFor(id, props.block);
  const show = () => {
    const page = pageOf(context, id);
    const file = fileOf(context, page, id);

    if (file) showFile(chip, file, context?.lang ?? DEFAULT_LANG);
    else showPage(chip, context, page);
  };

  show();
  if (!live || !context) return { dom: chip.anchor };
  const stopBook = context.book.subscribe(show);
  const stopDrive = watchDriveLinks(show);

  return {
    dom: chip.anchor,
    destroy: () => {
      stopBook();
      stopDrive();
    },
  };
}

export function withLinksHidden<Converted>(
  hidden: (id: string) => boolean,
  convert: () => Converted,
) {
  const outer = hiddenLinks;

  hiddenLinks = hidden;

  try {
    return convert();
  } finally {
    hiddenLinks = outer;
  }
}

function hiddenLabel(context: PageLinkContext | undefined) {
  const label = span("pagelinktitle");

  label.textContent = context ? context.t("aiExcludedChip") : UNNAMED;

  return label;
}

function exportPageLink(props: Reference, editor: object) {
  const id = pageIdOf(props.page);
  const context = contexts.get(editor);
  const day = dayOf(props.page);

  if (day) return exportDay(day, context?.lang ?? DEFAULT_LANG);
  if (id && hiddenLinks?.(id)) return { dom: hiddenLabel(context) };
  const anchor = anchorTo(id, props.block);

  anchor.textContent = linkLabel(context, id);

  return { dom: anchor };
}

function pageOfAnchor(element: HTMLElement) {
  const href = element.getAttribute("href") ?? "";
  const page = linkedPage(href);

  return page ? { page } : (linkedBlock(href) ?? false);
}

function dayOfTime(element: HTMLElement) {
  const day = dayOf(element.getAttribute("datetime") ?? "");

  return day ? { page: day } : false;
}

const spec = createInlineContentSpec(pageLinkConfig, {
  render: (inlineContent, update, editor, _node, getPos) => {
    const live = getPos() !== undefined;
    const day = dayOf(inlineContent.props.page);

    if (!day) return renderPageLink(inlineContent.props, editor, live);

    return renderDayLink(day, editor, live, (chosen) =>
      update(referenceTo(chosen)),
    );
  },
  toExternalHTML: (inlineContent, editor) =>
    exportPageLink(inlineContent.props, editor),
});

export const pageLinkSpec = {
  ...spec,
  implementation: {
    ...spec.implementation,
    node: spec.implementation.node.extend({
      parseHTML() {
        return [
          { tag: "a[href]", priority: ANCHOR_PRIORITY, getAttrs: pageOfAnchor },
          { tag: "time[datetime]", getAttrs: dayOfTime },
          ...(this.parent?.() ?? []),
        ];
      },
    }),
  },
};
