import * as Y from "yjs";
import { type ComputeScope } from "../database/compute";
import { ruleScope } from "../database/computedRows";
import { applyAutomations, hasRunningRule } from "../database/rules";
import { pagesLinkedIn } from "./links";
import { shortenedName } from "../files/download";
import { command } from "../platform/native";
import { Pages } from "./pageIndex";
import { clippedText } from "./clippedText";

export const AUTOMATION_ORIGIN = "automation";

export type RootKind = "workspace" | "drive";
export type Kind =
  RootKind | "page" | "database" | "row" | "chat" | "index" | "folder" | "file";
export interface Page {
  id: string;
  title: string;
  kind: Kind;
  parent: string | null;
  order: number;
  created?: number;
  icon: string;
  favorite: boolean;
  archived: number | null;
  updated: number;
  cover: string;
  coverPosition?: number;
  wide: boolean;
  ai?: string;
  aiExcluded?: boolean;
  rescued?: string;
  size?: number;
  type?: string;
  modified?: number;
  revision?: string;
}
export interface Stored {
  id: string;
  space: string;
  kind: Kind;
  title: string;
  body: string;
  parent: string | null;
  archived: boolean;
  props: string;
  links: string[];
  data: number[];
  rev: number;
}
export interface Entry {
  id: string;
  doc: Y.Doc;
  rev: number;
  kind: Kind;
  owner?: string;
}
export interface StoredState {
  rev: number;
  data: Uint8Array | null;
}
const REV_BYTES = 8;

function readState(buffer: ArrayBuffer): StoredState | null {
  if (buffer.byteLength === 0) return null;
  if (buffer.byteLength < REV_BYTES) throw Error("Invalid document state");
  const rev = Number(new DataView(buffer).getBigInt64(0, true));

  if (!Number.isSafeInteger(rev) || rev < 1)
    throw Error("Invalid document revision");
  const data =
    buffer.byteLength > REV_BYTES ? new Uint8Array(buffer, REV_BYTES) : null;

  return { rev, data };
}

export async function loadState(
  id: string,
  space: string,
  kind: Kind,
  after: number,
) {
  const buffer = await command<ArrayBuffer>("load_state", {
    id,
    space,
    kind,
    after,
  });

  return readState(buffer);
}
export function freshPage(
  id: string,
  title: string,
  kind: Kind,
  parent: string | null,
): Page {
  const now = Date.now();

  return {
    id,
    title,
    kind,
    parent,
    order: now,
    created: now,
    icon: "",
    favorite: false,
    archived: null,
    updated: now,
    cover: "",
    wide: false,
  };
}
export function createdAt(page: Pick<Page, "created" | "order">) {
  return page.created ?? page.order;
}
export function unpack(data: number[]) {
  const doc = new Y.Doc();

  Y.applyUpdate(doc, Uint8Array.from(data));

  return doc;
}

type PageLookup = { get: (id: string) => Page | undefined };

export function mayMove(pages: PageLookup, id: string, parent: string | null) {
  const seen = new Set([id]);
  let target = true;

  while (parent) {
    if (seen.has(parent)) return false;
    seen.add(parent);
    const p = pages.get(parent);

    if (!p || p.archived) return !target;
    target = false;
    parent = startsCycle(pages, p) ? null : p.parent;
  }

  return true;
}

function startsCycle(pages: PageLookup, page: Page) {
  let smallest = page.id;
  const seen = new Set([page.id]);
  let at = page.parent ? pages.get(page.parent) : undefined;

  while (at) {
    if (at.id === page.id) return smallest === page.id;
    if (seen.has(at.id)) return false;
    seen.add(at.id);
    if (at.id < smallest) smallest = at.id;
    at = at.parent ? pages.get(at.parent) : undefined;
  }

  return false;
}

function ancestorCount(pages: PageLookup, id: string) {
  const seen = new Set([id]);
  let parent = pages.get(id)?.parent;

  while (parent && !seen.has(parent) && pages.get(parent)) {
    seen.add(parent);
    parent = pages.get(parent)?.parent;
  }

  return seen.size - 1;
}

function childrenFirst(ids: string[], pages: PageLookup) {
  return [...ids]
    .reverse()
    .map((id) => ({ id, depth: ancestorCount(pages, id) }))
    .sort((a, b) => b.depth - a.depth)
    .map(({ id }) => id);
}

export function treeParent(pages: PageLookup, page: Page) {
  const parent = page.parent ? pages.get(page.parent) : undefined;

  if (!parent || parent.archived || startsCycle(pages, page)) return null;

  return parent.id;
}

export const MAX_TITLE = 200;
const MAX_FILE_NAME = 255;
const FORGET_BATCH = 256;
const NOT_ERASED = "Not every page could be erased";

function newTitle(title: string, kind: Kind) {
  return kind === "file" || kind === "folder"
    ? shortenedName(title, MAX_FILE_NAME).toWellFormed()
    : clippedText(title, MAX_TITLE);
}

type Gone = (id: string) => void;
type Remover = (order: string[], gone: Gone) => Promise<void>;

export type ManyRemoved = (ids: string[]) => Promise<string[]>;

function oneByOne(remove: (id: string) => Promise<unknown>): Remover {
  return async (order, gone) => {
    for (const id of order) {
      await remove(id);
      gone(id);
    }
  };
}

function inBatches(removeMany: ManyRemoved): Remover {
  return async (order, gone) => {
    for (let start = 0; start < order.length; start += FORGET_BATCH) {
      const batch = order.slice(start, start + FORGET_BATCH);
      const asked = new Set(batch);
      const done = (await removeMany(batch)).filter((id) => asked.has(id));

      done.forEach(gone);
      if (done.length < batch.length) throw Error(NOT_ERASED);
    }
  };
}

export async function forgetNotes(ids: string[]) {
  const forgotten = await command<unknown>("forget_notes", { ids });

  return Array.isArray(forgotten)
    ? forgotten.filter((id): id is string => typeof id === "string")
    : [];
}

const THROTTLED_EDIT_INTERVAL_MS = 5000;
const MODIFIED = "Notebook was modified";
const REFUSED = "Invalid notebook data";

export function branchOf(
  pages: Pick<ReadonlyMap<string, Page>, "get" | "values">,
  id: string,
) {
  const root = pages.get(id);

  if (!root) return [];
  const children = new Map<string, string[]>();

  for (const p of pages.values()) {
    if (!p.parent || p.archived !== root.archived) continue;
    const list = children.get(p.parent) ?? [];

    list.push(p.id);
    children.set(p.parent, list);
  }

  const pending = [id],
    seen = new Set<string>();
  const hangsHere = (child: string) => !startsCycle(pages, pages.get(child)!);

  for (let i = 0; i < pending.length; i++) {
    const target = pending[i];

    if (seen.has(target)) continue;
    seen.add(target);
    pending.push(...(children.get(target) ?? []).filter(hangsHere));
  }

  return [...seen];
}

export class Notebook {
  entries = new Map<string, Entry>();
  private rowChanges = new Map<string, Set<string>>();
  dirty = new Set<string>();
  listeners = new Set<() => void>();
  tick = 0;
  saves = 0;
  error = "";
  busy = false;
  onSaved?: (entries: Entry[]) => void;
  onArrived?: (entry: Entry) => void;
  private refusals = new Map<string, string>();
  private queue: Promise<void> = Promise.resolve();
  private timer: ReturnType<typeof setTimeout> | undefined;
  readonly pages: Pages;
  constructor(
    public id: string,
    public manifest: Entry,
  ) {
    this.watch(manifest);
    this.pages = new Pages(this, (shard) => loadState(shard, id, "index", 0));
  }
  static async openManifest(id: string, kind: RootKind = "workspace") {
    const buffer = await command<ArrayBuffer>("load_manifest", { id, kind });
    const state = readState(buffer);

    if (!state?.data) throw Error("Invalid notebook");
    const doc = new Y.Doc();

    Y.applyUpdate(doc, state.data);

    return new Notebook(id, { id, kind, doc, rev: state.rev });
  }
  static async open(id: string, kind: RootKind = "workspace") {
    const book = await Notebook.openManifest(id, kind);

    await book.pages.open();
    const account = await command("account_info", { space: id }).catch(() => 1);

    if (!account) await book.pages.settle();

    return book;
  }
  static async create(title: string, kind: RootKind = "workspace") {
    const id = crypto.randomUUID();
    const doc = new Y.Doc();
    const book = new Notebook(id, { id, doc, kind, rev: 0 });

    book.pages.settled = true;
    book.rename(title);
    await book.flush();

    return book;
  }
  get title() {
    return String(this.manifest.doc.getMap("meta").get("title") ?? "");
  }
  rename(title: string) {
    this.manifest.doc
      .getMap("meta")
      .set("title", clippedText(title, MAX_TITLE));
  }
  get settings() {
    return this.manifest.doc.getMap<unknown>("settings");
  }
  editedAt(page: Page) {
    return this.pages.editedAt(page);
  }
  dated(id: string): Page | undefined {
    const page = this.pages.get(id);

    return page && { ...page, updated: this.editedAt(page) };
  }
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);

    return () => {
      this.listeners.delete(fn);
    };
  };
  snapshot = () => this.tick;
  notify() {
    this.tick++;
    for (const fn of this.listeners) fn();
  }
  watch(e: Entry) {
    this.entries.set(e.id, e);
    e.doc.getMap("meta").observe((event, transaction) => {
      const change = event.changes.keys.get("text");

      if (!change || transaction.origin === "remote") return;
      if ((change.oldValue ?? "") !== e.doc.getMap("meta").get("text"))
        this.markEdited(e.id, THROTTLED_EDIT_INTERVAL_MS, transaction.origin);
    });

    if (e.kind === "row") {
      e.doc.getMap("properties").observe((event, transaction) => {
        if (transaction.origin === "remote") return;
        this.markEdited(e.id, 0, transaction.origin);
        if (transaction.origin != null) return;
        const changed = this.rowChanges.get(e.id) ?? new Set<string>();

        for (const key of event.keysChanged) changed.add(key);
        this.rowChanges.set(e.id, changed);
      });
    }

    e.doc.on("update", (_update: Uint8Array, origin: unknown) => {
      if (origin === "remote") {
        this.onArrived?.(e);
        this.notify();

        return;
      }

      if (e.kind === "database")
        this.markEdited(e.id, THROTTLED_EDIT_INTERVAL_MS, origin);
      this.dirty.add(e.id);
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        void this.flush().catch(() => {});
      }, 90);
      this.notify();
    });
  }
  private markEdited(id: string, interval: number, origin: unknown) {
    const page = this.pages.get(id);

    if (!page) return;
    this.stampEdit(page, interval, origin);
    this.markDatabaseEdited(page, origin);
  }
  private markDatabaseEdited(row: Page, origin?: unknown) {
    const database =
      row.kind === "row" && row.parent ? this.pages.get(row.parent) : undefined;

    if (database?.kind === "database")
      this.stampEdit(database, THROTTLED_EDIT_INTERVAL_MS, origin);
  }
  private stampEdit(page: Page, interval: number, origin: unknown) {
    const now = Date.now();

    if (now - this.editedAt(page) < interval) return;
    this.pages.touch(page.id, now, origin);
  }
  async load(id: string) {
    const current = this.entries.get(id);

    if (current) return current;
    const n = await command<Stored | null>("load", { id });

    if (!n || n.space !== this.id) throw Error("Document unavailable");
    const existing = this.entries.get(id);

    if (existing) return existing;
    const e = { id, doc: unpack(n.data), rev: n.rev, kind: n.kind };

    this.watch(e);
    if (n.kind === "row" && n.parent) await this.pages.rowsOf(n.parent);
    this.onArrived?.(e);

    return e;
  }
  add(
    title: string,
    kind: Kind = "page",
    parent: string | null = null,
    id: string = crypto.randomUUID(),
  ) {
    if (!mayMove(this.pages, id, parent) || this.pages.has(id))
      throw Error("Invalid parent or ID");
    const page = freshPage(id, newTitle(title, kind), kind, parent);
    const e = { id, doc: new Y.Doc(), rev: 0, kind };

    this.watch(e);
    if (kind === "row") this.rowChanges.set(id, new Set());
    e.doc.getMap("meta").set("title", page.title);
    this.pages.set(id, page);

    return e;
  }
  skipAutomations(id: string) {
    this.rowChanges.delete(id);
  }
  async change(
    id: string,
    patch: Partial<
      Pick<
        Page,
        | "title"
        | "icon"
        | "parent"
        | "order"
        | "favorite"
        | "archived"
        | "wide"
        | "cover"
        | "coverPosition"
        | "ai"
        | "aiExcluded"
      >
    >,
  ) {
    const e = this.entries.get(id) ?? (await this.load(id));
    const page = this.pages.get(id);

    if (!page) throw Error("Document unavailable");
    if (patch.parent !== undefined && !mayMove(this.pages, id, patch.parent))
      throw Error("Invalid parent");
    const title = (patch.title ?? page.title).toWellFormed();
    const next = { ...page, ...patch, title, updated: Date.now() };

    this.pages.set(id, next);
    this.markDatabaseEdited(page);
    e.doc.getMap("meta").set("title", next.title);
    this.dirty.add(id);
  }
  branch(id: string) {
    return branchOf(this.pages, id);
  }
  release(id: string) {
    this.entries.delete(id);
    this.dirty.delete(id);
    this.refusals.delete(id);
  }
  discardUnsaved(id: string) {
    if (this.entries.get(id)?.rev) throw Error("Document already saved");
    this.unlist([id]);
  }
  private ownedRows(pages: Page[]) {
    const databases = new Set(
      pages.filter((p) => p.kind === "database").map((p) => p.id),
    );
    const owned = pages.filter(
      (p) => p.kind === "row" && databases.has(p.parent ?? ""),
    );

    return new Set(owned.map((p) => p.id));
  }
  async trashBranch(id: string, archived: number | null) {
    await this.pages.whole();
    const branch = this.branch(id).flatMap((t) => this.pages.get(t) ?? []);
    const updated = Date.now();

    this.pages.setAll(branch.map((p) => ({ ...p, archived, updated })));
    await this.flush();
  }
  record(e: Entry): Stored {
    const meta = e.doc.getMap("meta"),
      p = this.pages.get(e.id),
      listed =
        e.kind === "workspace" || e.kind === "drive" || e.kind === "index",
      body = String(meta.get("text") ?? "");
    const links = pagesLinkedIn(body);

    return {
      id: e.id,
      space: this.id,
      kind: e.kind,
      title: p?.title ?? String(meta.get("title") ?? ""),
      parent: e.kind === "index" ? (e.owner ?? null) : (p?.parent ?? null),
      archived: !listed && (!p || !!p.archived),
      body,
      links,
      props: JSON.stringify(e.doc.getMap("properties").toJSON()),
      data: Array.from(Y.encodeStateAsUpdate(e.doc)),
      rev: e.rev,
    };
  }
  private unlist(ids: string[]) {
    this.pages.deleteAll(ids);

    for (const id of ids) {
      this.release(id);
      this.rowChanges.delete(id);
    }
  }
  private async detach(ids: string[]) {
    const leaving = new Set(ids);

    for (const page of [...this.pages.values()])
      if (page.parent && leaving.has(page.parent) && !leaving.has(page.id))
        await this.change(page.id, { parent: null });
  }
  private async removeAll(
    ids: string[],
    kept: Map<string, Page>,
    removeInOrder: Remover,
  ) {
    const rows = this.ownedRows([...kept.values()]);
    const erased = new Set<string>();
    const order = childrenFirst(ids, kept).filter((id) => !rows.has(id));

    try {
      await removeInOrder(order, (id) => {
        erased.add(id);
        if (kept.get(id)?.kind === "database") this.pages.forgetOwner(id);
      });
    } catch (error) {
      const gone = (p: Page) =>
        erased.has(p.id) || (rows.has(p.id) && erased.has(p.parent ?? ""));

      this.pages.setAll([...kept.values()].filter((p) => !gone(p)));
      await this.flush();
      throw error;
    }
  }
  async erase(ids: string[], remove: (id: string) => Promise<unknown>) {
    await this.eraseWith(ids, oneByOne(remove));
  }
  async eraseMany(ids: string[], removeMany: ManyRemoved = forgetNotes) {
    await this.eraseWith(ids, inBatches(removeMany));
  }
  private async eraseWith(ids: string[], removeInOrder: Remover) {
    await this.pages.whole();
    const listed = ids.flatMap((id) => this.pages.get(id) ?? []);
    const kept = new Map(listed.map((page) => [page.id, page]));

    await this.detach(ids);
    await this.flush();
    this.unlist(ids);
    await this.flush();
    await this.removeAll(ids, kept, removeInOrder);
    await this.flush();
  }
  private take() {
    const ids = [...this.dirty].slice(0, 1000);

    for (const id of ids) this.dirty.delete(id);

    return ids.flatMap((id) => this.entries.get(id) ?? []);
  }
  private async runRules(
    entry: Entry,
    page: Page,
    changed: Set<string>,
    scopes: Map<string, Promise<ComputeScope>>,
  ) {
    const db = await this.load(page.parent!).catch(() => null);

    if (db?.kind !== "database") {
      this.rowChanges.delete(entry.id);

      return;
    }

    const event = entry.rev ? "change" : "create";
    const scope = hasRunningRule(db, event, changed)
      ? await this.sharedScope(db, scopes)
      : undefined;

    this.rowChanges.delete(entry.id);
    applyAutomations(
      this,
      db,
      entry,
      page.title,
      event,
      changed,
      undefined,
      undefined,
      scope,
    );
  }
  private sharedScope(db: Entry, scopes: Map<string, Promise<ComputeScope>>) {
    const loading = scopes.get(db.id) ?? ruleScope(this, db);

    scopes.set(db.id, loading);

    return loading;
  }
  private async automate(entries: Entry[]) {
    const scopes = new Map<string, Promise<ComputeScope>>();

    for (const entry of entries) {
      const changed = this.rowChanges.get(entry.id);
      const page = this.pages.get(entry.id);

      if (!changed || !page?.parent || page.archived) continue;
      await this.runRules(entry, page, changed, scopes);
    }
  }
  private async save(entries: Entry[], unsaved: Set<Entry>) {
    if (!entries.length) return;
    const notes = entries.map((entry) => this.record(entry));

    await command("save", { notes });

    for (const [index, entry] of entries.entries()) {
      entry.rev = Math.max(entry.rev, notes[index].rev + 1);
      unsaved.delete(entry);
      this.refusals.delete(entry.id);
    }
  }
  private async latest(entry: Entry) {
    const state = await loadState(entry.id, this.id, entry.kind, entry.rev);

    if (!state || state.data || state.rev >= entry.rev) return state;

    return loadState(entry.id, this.id, entry.kind, 0);
  }
  private async caughtUp(entries: Entry[]) {
    const current: Entry[] = [];

    for (const entry of entries) {
      const state = await this.latest(entry);

      if (!state && entry.rev > 0) {
        this.release(entry.id);
        continue;
      }

      if (state?.data) Y.applyUpdate(entry.doc, state.data, "remote");
      if (state) entry.rev = state.rev;
      current.push(entry);
    }

    return current;
  }
  private async saveEach(
    entries: Entry[],
    unsaved: Set<Entry>,
    refused: Set<Entry>,
  ) {
    const failures: unknown[] = [];

    for (const entry of entries)
      await this.save([entry], unsaved).catch((error) => {
        if (String(error).includes(REFUSED)) {
          refused.add(entry);
          this.refusals.set(entry.id, String(error));
        }

        failures.push(error);
      });
    if (failures.length) throw failures[0];
  }
  private async store(
    entries: Entry[],
    unsaved: Set<Entry>,
    refused: Set<Entry>,
  ) {
    try {
      return await this.save(entries, unsaved);
    } catch (error) {
      if (!String(error).includes(MODIFIED))
        return this.saveEach(entries, unsaved, refused);
    }

    const current = await this.caughtUp(entries);

    try {
      await this.save(current, unsaved);
    } catch {
      await this.saveEach(current, unsaved, refused);
    }
  }
  private requeue(unsaved: Set<Entry>, refused: Set<Entry>) {
    for (const entry of unsaved)
      if (this.entries.get(entry.id) === entry && !refused.has(entry))
        this.dirty.add(entry.id);
  }
  private async write(): Promise<void> {
    const entries = this.take();

    if (!entries.length) return;
    const unsaved = new Set(entries);
    const refused = new Set<Entry>();

    this.busy = true;
    this.notify();

    try {
      await this.automate(entries);
      await this.store(entries, unsaved, refused);
      this.onSaved?.(entries.filter((entry) => !unsaved.has(entry)));
      this.saves++;
      this.error = [...this.refusals.values()].at(0) ?? "";
    } catch (error) {
      this.requeue(unsaved, refused);
      this.error = String(error);
      throw error;
    } finally {
      this.busy = false;
      this.notify();
    }

    if (this.dirty.size) await this.write();
  }
  retry() {
    for (const id of this.refusals.keys())
      if (this.entries.has(id)) this.dirty.add(id);

    return this.flush();
  }
  flush() {
    clearTimeout(this.timer);
    this.queue = this.queue.catch(() => {}).then(() => this.write());

    return this.queue;
  }
}
