import type { Entry, Page } from "../notebook/notebook";
import { command } from "../platform/native";
import {
  readPassage,
  fusedHits,
  hitKey,
  searchContent,
  searchTerms,
  semanticContent,
  type SearchHit,
} from "../search/search";
import { blocks } from "../notebook/content";
import { blockMarkdown } from "../notebook/pageMarkdown";
import { clippedText } from "../notebook/clippedText";
import { pagesLinkedIn } from "../notebook/links";
import { withLinksHidden } from "../editor/pageLinkSpec";
import { markdownForAi } from "./aiPages";
import { automations } from "../database/rules";
import { fields, views } from "../database/fields";
import { databaseGuide } from "../database/databaseGuide";
import { textArg, type ToolArgs } from "./toolArguments";
import { queryDatabase } from "./queryDatabase";
import { DRIVE_TITLE } from "../drive/drive";
import {
  driveAttachments,
  driveCitation,
  driveMatches,
  driveTree,
  isDriveTarget,
  readDriveFile,
} from "./driveTools";
import type { AgentRun } from "./AgentRun";

const TREE_PAGE_SIZE = 50;
const TREE_MAX_DEPTH = 8;
const SEARCH_QUERY = 256;
const ID_LENGTH = 36;
const TOPIC_LENGTH = 32;
const MAX_MATCHES = 50;
const MAX_BACKLINKS = 100;
const MAX_CITATIONS = 32;
const QUOTE_LENGTH = 320;
const PAGE_BLOCKS = 40;
const BLOCK_TEXT = 8000;
const PAGE_TEXT = 32000;
const SCOPES = ["notebook", "drive", "all"];
const DRIVE_SHARE = 15;

export interface ToolRequest {
  name: string;
  args: ToolArgs;
  id: string;
  pages: Map<string, Page>;
  visible: Page[];
  excluded: (id: unknown) => boolean;
}

type ReadTool = (run: AgentRun, request: ToolRequest) => unknown;

function context(run: AgentRun) {
  const open = run.current ? run.page(run.current.id) : undefined;
  const visibleOpen = open && !open.archived && open.kind !== "chat";

  if (visibleOpen) run.shared.add(open.id);

  return {
    open_page: visibleOpen
      ? { id: open.id, title: open.title, kind: open.kind }
      : null,
    attached: run.attached.map((key) => ({
      id: key,
      title: run.page(key)?.title ?? "",
    })),
    ...(run.drive ? { drive: { id: run.drive.id, title: DRIVE_TITLE } } : {}),
  };
}

function withinDepth(page: Page, pages: Map<string, Page>, depth: number) {
  let level = 0;

  while (page.parent && level <= depth) {
    const parent = pages.get(page.parent);

    if (!parent) return false;
    page = parent;
    level++;
  }

  return level <= depth;
}

function workspaceTree(run: AgentRun, { args, pages, visible }: ToolRequest) {
  if (isDriveTarget(run, args.parent)) return driveTree(run, args);
  const depth = Math.min(TREE_MAX_DEPTH, Number(args.depth ?? 0));
  const offset = Number(args.offset ?? 0);
  const tree = visible
    .filter((page) =>
      args.parent
        ? page.parent === args.parent
        : withinDepth(page, pages, depth),
    )
    .slice(offset, offset + TREE_PAGE_SIZE);

  tree.forEach((page) => run.shared.add(page.id));

  return tree.map((page) => ({
    id: page.id,
    title: page.title,
    parent: page.parent,
    kind: page.kind,
  }));
}

function titleHits(visible: Page[], matched: Set<string>, query: string) {
  return visible
    .filter(
      (page) =>
        !matched.has(page.id) &&
        page.title.toLowerCase().includes(query.toLowerCase()),
    )
    .map((page) => ({
      doc: page.id,
      file: null,
      name: "",
      snippet: "",
      offset: 0,
    }));
}

function withheld(run: AgentRun, request: ToolRequest, page: Page) {
  const { args } = request;

  return (
    request.excluded(page.id) ||
    (!!args.since && run.book.editedAt(page) < Number(args.since))
  );
}

function hiddenFromSearch(run: AgentRun, request: ToolRequest, page: Page) {
  const { args } = request;

  return (
    page.archived ||
    page.kind === "chat" ||
    withheld(run, request, page) ||
    (!!args.parent && page.parent !== args.parent) ||
    (!!args.database && page.parent !== args.database)
  );
}

function withheldPages(run: AgentRun, request: ToolRequest) {
  return [...request.pages.values()]
    .filter((page) => withheld(run, request, page))
    .map((page) => page.id);
}

function rankedHits(
  request: ToolRequest,
  exactHits: SearchHit[],
  similar: SearchHit[],
  query: string,
) {
  const hits = fusedHits([exactHits, similar]);
  const found = new Set(exactHits.map((hit) => hit.doc));
  const titled = titleHits(request.visible, found, query);
  const listed = new Set(hits.map(hitKey));

  return {
    hits: [...hits, ...titled.filter((hit) => !listed.has(hitKey(hit)))],
    exact: new Set([...exactHits, ...titled].map(hitKey)),
  };
}

function linksHidden(entry: Entry, request: ToolRequest) {
  const stored = entry.doc.getMap("meta").get("text");

  return pagesLinkedIn(typeof stored === "string" ? stored : "").some((id) =>
    request.excluded(id),
  );
}

function folded(text: string) {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

async function shownSnippet(
  run: AgentRun,
  request: ToolRequest,
  hit: SearchHit,
  page: Page,
  onlySimilar: boolean,
) {
  if (hit.file) return hit.snippet;
  const entry = await run.book.load(page.id);

  if (!linksHidden(entry, request)) return hit.snippet;
  if (onlySimilar) return null;
  const visible = folded(
    page.title + "\n" + markdownForAi(entry, request.excluded),
  );
  const terms = searchTerms(textArg(request.args.query, SEARCH_QUERY));

  return terms.every((term) => visible.includes(folded(term))) ? "" : null;
}

function searchScope(run: AgentRun, args: ToolArgs) {
  const scope = textArg(args.scope ?? (run.drive ? "all" : "notebook"), 16);

  if (!SCOPES.includes(scope)) throw Error("scope is notebook, drive or all");
  if (scope !== "notebook" && !run.drive) throw Error("Drive unavailable");
  const inDrive = isDriveTarget(run, args.parent);
  const narrowed =
    !!args.database || !!args.since || (!!args.parent && !inDrive);

  return {
    notebook: scope !== "drive" && !inDrive,
    drive: scope !== "notebook" && !narrowed,
  };
}

async function search(run: AgentRun, request: ToolRequest) {
  const query = textArg(request.args.query, SEARCH_QUERY).trim();

  if (!query) throw Error("Enter search terms");
  const scope = searchScope(run, request.args);
  const found = scope.notebook
    ? await notebookSearch(run, request, query)
    : { matches: [], pending_attachments: 0 };
  const inDrive = scope.drive
    ? await driveMatches(run, query, request.args.parent)
    : [];

  const room = MAX_MATCHES - Math.min(inDrive.length, DRIVE_SHARE);

  return {
    matches: [...found.matches.slice(0, room), ...inDrive].slice(
      0,
      MAX_MATCHES,
    ),
    pending_attachments: found.pending_attachments,
  };
}

async function notebookSearch(
  run: AgentRun,
  request: ToolRequest,
  query: string,
) {
  const { args, pages } = request;

  await run.book.flush();
  const scope = args.database || args.parent;
  const parent = scope ? textArg(scope, ID_LENGTH) : undefined;
  const [result, similar] = await Promise.all([
    searchContent(run.book.id, query, parent),
    semanticContent(run.book.id, query, parent, withheldPages(run, request)),
  ]);
  const { hits, exact } = rankedHits(request, result.hits, similar, query);
  const matches = [];

  for (const hit of hits) {
    const page = pages.get(hit.doc);

    if (!page || hiddenFromSearch(run, request, page)) continue;
    const onlySimilar = !exact.has(hitKey(hit));
    const snippet = await shownSnippet(run, request, hit, page, onlySimilar);

    if (snippet === null) continue;
    run.shared.add(page.id);
    matches.push({
      id: page.id,
      title: page.title,
      file: hit.file,
      offset: hit.offset,
      name: hit.name,
      snippet,
    });
    if (matches.length === MAX_MATCHES) break;
  }

  return { matches, pending_attachments: result.pending };
}

function openedPage(run: AgentRun, { id, args }: ToolRequest) {
  const page = run.page(id);

  if (!page || page.archived || page.kind === "chat")
    throw Error("Unknown page");
  run.shared.add(id);

  return { space: run.book.id, doc: id, offset: Number(args.offset ?? 0) };
}

function listAttachments(run: AgentRun, request: ToolRequest) {
  if (isDriveTarget(run, request.id))
    return driveAttachments(run, request.id, request.args);

  return command("list_attachments", openedPage(run, request));
}

function readAttachment(run: AgentRun, request: ToolRequest) {
  if (isDriveTarget(run, request.id))
    return readDriveFile(run, request.id, request.args);
  const opened = openedPage(run, request);

  return readPassage(
    run.book.id,
    request.id,
    textArg(request.args.file, ID_LENGTH),
    opened.offset,
    true,
  );
}

async function inspectDatabase(run: AgentRun, request: ToolRequest) {
  openedPage(run, request);
  const db = await run.entry(request.id, false);

  if (db.kind !== "database") throw Error("Invalid database");

  return {
    fields: fields(db).toJSON(),
    views: views(db).toJSON(),
    automations: automations(db).toJSON(),
  };
}

async function backlinks(run: AgentRun, request: ToolRequest) {
  openedPage(run, request);
  const ids = await command<string[]>("backlinks", { id: request.id });

  return ids
    .flatMap((key) => {
      const page = request.pages.get(key);

      if (!page || page.archived || page.kind === "chat") return [];
      if (request.excluded(key)) return [];
      run.shared.add(key);

      return [{ id: key, title: page.title }];
    })
    .slice(0, MAX_BACKLINKS);
}

function blockPart(text: string, offset: number, from: number) {
  const part = clippedText(text.slice(from), BLOCK_TEXT);
  const end = from + part.length;

  if (end >= text.length) return part;

  return `${part}\n[Block cut off here. Read on with offset ${offset} and from ${end}.]`;
}

async function readPage(run: AgentRun, { id, args, excluded }: ToolRequest) {
  if (isDriveTarget(run, id))
    throw Error("This is a Drive item: use read_attachment for a file");
  const entry = await run.entry(id, false);
  const offset = Number(args.offset ?? 0);
  const from = Number(args.from ?? 0);
  const shown = (block: ReturnType<typeof blocks>[number], index: number) =>
    "[b:" +
    block.id +
    "] " +
    blockPart(blockMarkdown(block), offset + index, index ? 0 : from);

  run.shared.add(id);

  return withLinksHidden(excluded, () =>
    clippedText(
      blocks(entry)
        .slice(offset, offset + PAGE_BLOCKS)
        .map(shown)
        .join("\n"),
      PAGE_TEXT,
    ),
  );
}

async function citedText(run: AgentRun, request: ToolRequest, title: string) {
  const { args, id, excluded } = request;
  const offset = Number(args.offset ?? 0);
  const file = args.file ? textArg(args.file, ID_LENGTH) : null;

  if (!file)
    return {
      file,
      offset,
      page: 0,
      name: title,
      text: markdownForAi(await run.book.load(id), excluded),
    };
  const passage = await readPassage(run.book.id, id, file, offset, true);

  return {
    file,
    offset,
    page: passage.page ?? 0,
    name: passage.name,
    text: passage.text,
  };
}

async function citeDrive(run: AgentRun, request: ToolRequest, quote: string) {
  const { id, args } = request;
  const offset = Number(args.offset ?? 0);
  const passage = await readDriveFile(run, id, args);
  const start = passage.text.indexOf(quote);

  if (start < 0) throw Error("Quote not found in source");
  const prefix = passage.text.slice(0, start);

  run.citations.push(
    driveCitation(run, id, {
      name: passage.name,
      snippet: quote,
      matched: quote,
      page: (passage.page ?? 0) + prefix.split("\f").length - 1,
      offset: offset + Array.from(prefix).length,
    }),
  );

  return { quote, link: "source:" + run.citations.length, title: passage.name };
}

function checkedQuote(run: AgentRun, args: ToolArgs) {
  if (run.citations.length >= MAX_CITATIONS) throw Error("Source unavailable");
  const quote = textArg(args.quote, QUOTE_LENGTH).trim();

  if (!quote || quote.includes("\0") || quote.includes("\f"))
    throw Error("Invalid quote");

  return quote;
}

async function cite(run: AgentRun, request: ToolRequest) {
  const { id, args } = request;

  if (isDriveTarget(run, id))
    return citeDrive(run, request, checkedQuote(run, args));
  const page = run.book.pages.get(id);

  if (!page || page.archived || page.kind === "chat")
    throw Error("Source unavailable");
  const quote = checkedQuote(run, args);
  const source = await citedText(run, request, page.title);
  const start = source.text.indexOf(quote);

  if (start < 0) throw Error("Quote not found in source");
  const prefix = source.text.slice(0, start);
  const pageIndex = source.file
    ? source.page + prefix.split("\f").length - 1
    : source.page;

  run.citations.push({
    doc: id,
    file: source.file,
    name: source.name,
    snippet: quote,
    matched: quote,
    page: pageIndex,
    offset: (source.file ? source.offset : 0) + Array.from(prefix).length,
  });
  run.shared.add(id);

  return {
    quote,
    link: "source:" + run.citations.length,
    title: source.name,
  };
}

const READ_HANDLERS = new Map<string, ReadTool>([
  [
    "ask_user",
    async (run, { args }) => ({
      answer: await run.ask(textArg(args.question), ""),
    }),
  ],
  [
    "database_guide",
    (_, { args }) => ({
      reference: databaseGuide(textArg(args.topic, TOPIC_LENGTH)),
    }),
  ],
  ["get_context", context],
  ["workspace_tree", workspaceTree],
  ["search", search],
  ["list_attachments", listAttachments],
  ["read_attachment", readAttachment],
  ["backlinks", backlinks],
  ["inspect_database", inspectDatabase],
  ["cite", cite],
  ["read_page", readPage],
  ["query_database", queryDatabase],
]);

export function readTool(name: string) {
  return READ_HANDLERS.get(name);
}
