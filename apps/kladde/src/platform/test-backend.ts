import * as Y from "yjs";
import { contentHash } from "../files/attachments";
import {
  headsOf,
  revisionOf,
  stateOf,
  type Revision,
} from "../drive/revisions";
import type { Stored } from "../notebook/notebook";

interface SimulatedSync {
  error?: string;
  report?: Record<string, unknown>;
  backend?: "relay" | "icloud";
}

interface SimulatedIcloud {
  offered: boolean;
  account: string;
  exists: boolean | null;
}

const ICLOUD = "kladde-test-icloud";
const TEST_PHRASE = Array.from(
  { length: 24 },
  (_, index) => `wort${index + 1}`,
);
const WRONG_PASSWORD = "falsches-passwort";

function simulatedIcloud(): SimulatedIcloud {
  return JSON.parse(
    localStorage.getItem(ICLOUD) ??
      '{"offered":false,"account":"unknown","exists":null}',
  );
}

interface IcloudInput {
  action: string;
  password: string | null;
  previous: string | null;
  recovery: string | null;
  confirm: [string, string];
}

interface RelayInput {
  action: string;
  password: string;
  previous_password: string | null;
  confirm: [string, string];
}

const ROTATIONS = ["recover", "change", "revoke"];

function rotationRefusal(
  password: string | null,
  previous: string | null,
  [first, second]: [string, string],
) {
  if (previous === password) return "sync:same_password";

  return first === TEST_PHRASE[2] && second === TEST_PHRASE[15]
    ? null
    : "Recovery confirmation incorrect";
}

function icloudRefusal(icloud: SimulatedIcloud, input: IcloudInput) {
  if (icloud.account !== "available") return "sync:icloud_signed_out";
  if (input.action === "create" && icloud.exists) return "sync:icloud_exists";
  if (input.action !== "create" && !icloud.exists) return "sync:icloud_missing";
  if ([input.password, input.previous].includes(WRONG_PASSWORD))
    return "sync:icloud_password";
  if (input.action === "join") return null;

  return rotationRefusal(input.password, input.previous, input.confirm);
}

function simulatedRelayConnect(input: RelayInput, space: string) {
  const refusal = ROTATIONS.includes(input.action)
    ? rotationRefusal(input.password, input.previous_password, input.confirm)
    : null;

  if (refusal) throw new Error(refusal);
  localStorage.setItem(
    "kladde-test-sync",
    JSON.stringify({ rotated: ROTATIONS.includes(input.action) }),
  );

  return space;
}

function simulatedIcloudConnect(input: IcloudInput, space: string) {
  const icloud = simulatedIcloud();
  const refusal = icloudRefusal(icloud, input);

  if (refusal) throw new Error(refusal);
  localStorage.setItem(
    ICLOUD,
    JSON.stringify({
      ...icloud,
      exists: true,
      rotated: ROTATIONS.includes(input.action),
    }),
  );
  localStorage.setItem(
    "kladde-test-sync",
    JSON.stringify({ backend: "icloud" }),
  );

  return space;
}

function simulatedSync(): SimulatedSync | null {
  return JSON.parse(localStorage.getItem("kladde-test-sync") ?? "null");
}

interface SimulatedBooks {
  remote: string[];
  excluded: string[];
  titles: Record<string, string>;
  primary: string;
}

const SYNC_BOOKS = "kladde-test-sync-books";
const TRANSFERS = "kladde-test-transfers";
const DRIVE_SYNC = "kladde-test-drive-sync";
const DRIVE_INDEXING = "kladde-test-drive-indexing";
const TRANSFER_JOBS = "kladde-test-transfer-jobs";
const PINS = "kladde-test-pins";
const OFFLINE = "kladde-test-offline";
const OFFLINE_USAGE = "kladde-test-offline-usage";
const STORAGE = "kladde-test-storage";
const DRIVE_OFF = "kladde-test-drive-off";
const FINDER = "kladde-test-finder";
const FINDER_ALLOWED = "kladde-test-finder-allowed";
const FINDER_EVICT = "kladde-test-finder-evict";
const DRIVE_TEXTS = "kladde-test-drive-texts";
const DRIVE_PAGE = 50;
const DRIVE_DEPTH = 64;
const DRIVE_FAMILIES: [string, RegExp][] = [
  ["image", /\.(jpe?g|png|gif|heic|webp)$/i],
  ["pdf", /\.pdf$/i],
  ["document", /\.(docx?|odt|rtf|pages)$/i],
  ["spreadsheet", /\.(xlsx?|ods|numbers|csv)$/i],
  ["presentation", /\.(pptx?|odp|key)$/i],
  ["audio", /\.(m4a|mp3|wav)$/i],
  ["video", /\.(mp4|mov|m4v)$/i],
  ["text", /\.(txt|md)$/i],
  ["archive", /\.zip$/i],
];

interface DriveText {
  status: string;
  text?: string;
  labels?: string[];
}

interface DriveFilter {
  folder?: string | null;
  families?: string[];
}

function driveTexts(): Record<string, DriveText> {
  return JSON.parse(localStorage.getItem(DRIVE_TEXTS) ?? "{}");
}

function driveFamily(note: Stored) {
  if (note.kind === "folder") return "folder";

  return (
    DRIVE_FAMILIES.find(([, name]) => name.test(note.title))?.[0] ?? "other"
  );
}

function inDriveScope(
  data: Record<string, Stored>,
  note: Stored,
  folder: string | null,
) {
  let step: Stored | undefined = note;

  for (let depth = 0; step && depth < DRIVE_DEPTH; depth++) {
    if (step.archived) return false;
    if (folder && step.parent === folder) return true;
    step = step.parent ? data[step.parent] : undefined;
  }

  return !folder;
}

function driveHit(note: Stored, terms: string[], known: DriveText) {
  const text = known.text ?? "";
  const label = (known.labels ?? []).find((word) =>
    terms.some((term) => word.toLowerCase().includes(term)),
  );
  const inText = terms.find((term) => text.toLowerCase().includes(term));
  const at = inText ? text.toLowerCase().indexOf(inText) : -1;

  return {
    doc: note.id,
    file: null,
    name: note.title,
    snippet: at >= 0 ? text.replace(/\s+/g, " ") : "",
    offset: Math.max(0, at),
    page: 0,
    matched: at >= 0 ? text.slice(at, at + inText!.length) : (label ?? ""),
    label: at < 0 && !!label,
  };
}

function simulatedDriveSearch(
  data: Record<string, Stored>,
  args: Record<string, unknown>,
) {
  const filter = (args.filter ?? {}) as DriveFilter;
  const families = filter.families ?? [];
  const terms = String(args.query).toLowerCase().split(/\s+/).filter(Boolean);
  const texts = driveTexts();
  const hits = Object.values(data).flatMap((note) => {
    const known = texts[note.id] ?? { status: "pending" };
    const words = [note.title, known.text ?? "", ...(known.labels ?? [])]
      .join(" ")
      .toLowerCase();
    const fits =
      note.space === args.space &&
      (note.kind === "file" || note.kind === "folder") &&
      inDriveScope(data, note, filter.folder ?? null) &&
      (!families.length || families.includes(driveFamily(note))) &&
      terms.every((term) => words.includes(term));

    return fits ? [driveHit(note, terms, known)] : [];
  });
  const offset = Number(args.offset) || 0;

  return { hits: hits.slice(offset, offset + DRIVE_PAGE), pending: 0 };
}

function simulatedRecognition(id: string) {
  const known = driveTexts()[id];

  return known
    ? [
        {
          file: crypto.randomUUID(),
          name: "",
          status: known.status,
          labels: known.labels ?? [],
        },
      ]
    : [];
}

function driveSpace(data: Record<string, Stored>) {
  return Object.values(data).find((note) => note.kind === "drive")?.id;
}

function revisionsIn(note: Stored) {
  const doc = new Y.Doc();

  Y.applyUpdate(doc, Uint8Array.from(note.data));
  const files = doc.getMap<unknown>("files");
  const revisions = [...files.entries()].flatMap(
    ([id, value]) => revisionOf(id, value) ?? [],
  );

  return { doc, files, revisions };
}

interface ShownFile {
  doc: string;
  revision: string;
}

function currentView(revision: Revision | null) {
  if (!revision) return null;
  const { id, type, size, modified, at } = revision;

  return { id, type, size, modified, at };
}

function simulatedHeads(data: Record<string, Stored>, files: ShownFile[]) {
  return files.flatMap(({ doc, revision }) => {
    const note = data[doc];

    if (note?.kind !== "file") return [];
    const state = stateOf(revisionsIn(note).revisions);

    if (state.heads.length < 2 && state.current?.id === revision) return [];

    return [
      {
        doc,
        current: currentView(state.current),
        heads: state.heads.length,
        known: state.revisions.some((listed) => listed.id === revision),
      },
    ];
  });
}

function lineageOf(revisions: Revision[], start: string) {
  const found: string[] = [];
  let step = revisions.find((revision) => revision.id === start);

  while (step && !found.includes(step.id)) {
    found.push(step.id);
    const base: string | null = step.base;

    step = revisions.find((revision) => revision.id === base);
  }

  return found;
}

function simulatedVersionDelete(
  data: Record<string, Stored>,
  args: Record<string, unknown>,
) {
  const note = data[String(args.doc)];

  if (note?.kind !== "file") throw Error("Not a Drive file");
  const { doc, files, revisions } = revisionsIn(note);
  const heads = headsOf(revisions);
  const removed = lineageOf(revisions, String(args.revision));

  if (!removed.length || removed.some((id) => heads.includes(id)))
    throw Error("Invalid notebook data");
  for (const id of removed) files.delete(id);
  data[note.id] = {
    ...note,
    data: Array.from(Y.encodeStateAsUpdate(doc)),
    rev: note.rev + 1,
  };
  localStorage.setItem("kladde-test-notes", JSON.stringify(data));

  return removed;
}

function simulatedLinks(data: Record<string, Stored>, doc: string) {
  return Object.values(data)
    .filter(
      (note) =>
        note.links?.includes(doc) &&
        !note.archived &&
        data[note.space]?.kind === "workspace",
    )
    .map((note) => ({ id: note.id, space: note.space, title: note.title }))
    .slice(0, 50);
}

function simulatedStorage(data: Record<string, Stored>) {
  const stored = JSON.parse(localStorage.getItem(STORAGE) ?? "null");

  if (stored) return stored;
  if (!Object.values(data).some((note) => note.kind === "drive")) return null;
  const sizes = [...simulatedFiles.values()].map((bytes) => bytes.length);

  return {
    stored: sizes.reduce((sum, size) => sum + size, 0),
    waiting: 0,
    signed_in: false,
    icloud: false,
    server: null,
  };
}

function simulatedDriveSync() {
  const stored = JSON.parse(localStorage.getItem(DRIVE_SYNC) ?? "{}");

  return {
    space: null,
    syncing: false,
    stopped: null,
    waiting: 0,
    at: null,
    pulled: 0,
    pulling: 0,
    ...stored,
  };
}

function simulatedIndexing() {
  const stored = JSON.parse(localStorage.getItem(DRIVE_INDEXING) ?? "{}");

  return { files: 0, meaning: null, ...stored };
}

function simulatedTransfers() {
  const stored = JSON.parse(localStorage.getItem(TRANSFERS) ?? "{}");

  return { files: [], more: 0, done: 0, total: 0, paused: false, ...stored };
}

interface SimulatedTransfer {
  doc: string;
  direction: string;
}

function simulatedPins(): string[] {
  return JSON.parse(localStorage.getItem(PINS) ?? "[]");
}

function keepPins(docs: string[], on: boolean) {
  const pins = new Set(simulatedPins());

  for (const doc of docs) {
    if (on) pins.add(doc);
    else pins.delete(doc);
  }

  localStorage.setItem(PINS, JSON.stringify([...pins]));
}

function simulatedOffline() {
  const stored = JSON.parse(localStorage.getItem(OFFLINE) ?? "{}");
  const phone = new URLSearchParams(location.search).has("iphone");

  return {
    mode: phone ? "marked" : "all",
    cache: null,
    cellular: true,
    low_data: true,
    ...stored,
  };
}

function simulatedOfflineUsage() {
  const stored = JSON.parse(localStorage.getItem(OFFLINE_USAGE) ?? "{}");

  return { offline: 0, cached: 0, budget: null, ...stored };
}

function simulatedJobs() {
  const stored = JSON.parse(localStorage.getItem(TRANSFER_JOBS) ?? "{}");

  return { jobs: [], more: 0, ...stored };
}

function keepJobs(jobs: { doc: string; state: string }[]) {
  localStorage.setItem(
    TRANSFER_JOBS,
    JSON.stringify({ ...simulatedJobs(), jobs }),
  );
}

function dropSimulatedTransfers(gone: (file: SimulatedTransfer) => boolean) {
  const overview = simulatedTransfers();
  const jobs = simulatedJobs().jobs as (SimulatedTransfer & {
    state: string;
  })[];
  const dropped = jobs.filter(gone).length;

  keepJobs(jobs.filter((job) => !gone(job)));
  localStorage.setItem(
    TRANSFERS,
    JSON.stringify({
      ...overview,
      files: (overview.files as SimulatedTransfer[]).filter(
        (file) => !gone(file),
      ),
    }),
  );

  return dropped;
}

function changeSimulatedJob(name: string, doc: string) {
  const states: Record<string, string> = {
    pause_file_transfer: "paused",
    resume_file_transfer: "queued",
    retry_file_transfer: "queued",
  };
  const jobs = simulatedJobs().jobs as { doc: string; state: string }[];

  keepJobs(
    jobs.map((job) =>
      job.doc === doc ? { ...job, state: states[name], error: null } : job,
    ),
  );

  return jobs.some((job) => job.doc === doc);
}

function simulatedBooks(): SimulatedBooks {
  const stored = JSON.parse(localStorage.getItem(SYNC_BOOKS) ?? "{}");

  return { remote: [], excluded: [], titles: {}, primary: "", ...stored };
}

function keepBooks(books: SimulatedBooks) {
  localStorage.setItem(SYNC_BOOKS, JSON.stringify(books));
}

function simulatedChoices(data: Record<string, Stored>) {
  const books = simulatedBooks();
  const local = Object.values(data).filter((n) => n.kind === "workspace");
  const here = new Set(local.map((n) => n.id));
  const choice = (id: string, title: string | null, isLocal: boolean) => ({
    id,
    title,
    local: isLocal,
    remote: books.remote.includes(id),
    excluded: books.excluded.includes(id),
    primary: books.primary === id,
  });

  return [
    ...local.map((n) => choice(n.id, n.title, true)),
    ...books.remote
      .filter((id) => !here.has(id))
      .map((id) => choice(id, books.titles[id] ?? null, false)),
  ];
}

function simulatedExclusion(space: string, excluded: boolean) {
  const books = simulatedBooks();

  books.excluded = books.excluded.filter((id) => id !== space);
  if (excluded) books.excluded.push(space);
  keepBooks(books);
}

function simulatedRemoval(space: string) {
  const books = simulatedBooks();

  books.remote = books.remote.filter((id) => id !== space);
  books.excluded = books.excluded.filter((id) => id !== space);
  keepBooks(books);
}

function simulatedDeletion(data: Record<string, Stored>, space: string) {
  const workspaces = Object.values(data).filter((n) => n.kind === "workspace");

  if (!workspaces.some((n) => n.id === space))
    throw Error("Workspace not on this device");
  if (workspaces.length < 2)
    throw Error("The last notebook on this device stays");
  for (const note of Object.values(data))
    if (note.space === space) delete data[note.id];
  localStorage.setItem("kladde-test-notes", JSON.stringify(data));
  const books = simulatedBooks();

  if (books.remote.includes(space) && !books.excluded.includes(space))
    books.excluded.push(space);
  keepBooks(books);
}

const LEAVING = "kladde-test-leaving";

interface SimulatedUnsent {
  changes?: number;
  files?: number;
}

function simulatedRoots(data: Record<string, Stored>) {
  const books = simulatedBooks();
  const roots = Object.values(data).filter(
    (note) => note.kind === "workspace" || note.kind === "drive",
  );
  const ofAccount = (note: Stored) =>
    note.kind === "drive" || books.remote.includes(note.id);

  return {
    account: roots.filter(ofAccount),
    others: roots.filter((note) => !ofAccount(note)),
  };
}

function simulatedLeaving(data: Record<string, Stored>) {
  const unsent: Record<string, SimulatedUnsent> = JSON.parse(
    localStorage.getItem(LEAVING) ?? "{}",
  );
  const { account, others } = simulatedRoots(data);

  return {
    spaces: account.map((note) => {
      const waiting = unsent[note.kind === "drive" ? "drive" : note.id] ?? {};

      return {
        id: note.id,
        title: note.title,
        drive: note.kind === "drive",
        changes: waiting.changes ?? 0,
        files: waiting.files ?? 0,
      };
    }),
    others: others.filter((note) => note.kind === "workspace").length,
  };
}

function simulatedSignOut(data: Record<string, Stored>, everything: boolean) {
  const removed = new Set(
    simulatedRoots(data)
      .account.filter((note) => everything || note.kind === "drive")
      .map((note) => note.id),
  );

  for (const note of Object.values(data))
    if (removed.has(note.space)) delete data[note.id];
  localStorage.setItem("kladde-test-notes", JSON.stringify(data));
  localStorage.removeItem("kladde-test-sync");
  localStorage.removeItem(LEAVING);
  if (everything) localStorage.removeItem(SYNC_BOOKS);
}

function simulatedLink(link: unknown) {
  const books = simulatedBooks();

  if (typeof link === "string" && !books.remote.includes(link))
    books.remote.push(link);
  keepBooks(books);

  return books.remote;
}

const OPENED_SPACE = "kladde-test-opened-space";
const SCRIPTED_CALLS = "kladde-test-ai-calls";
const SCRIPTED_ANSWER = "kladde-test-ai-answer";
const ROW_PAGE = 5000;
const VERSIONS = "kladde-test-versions";
const STEADY_INTERVAL = "kladde-test-version-interval";
const PAUSE_SECONDS = 30;
const STEADY_SECONDS = 180;
const LARGE_LOSS = 200;
const LOSS_SHARE = 10;
const SHARE_FLOOR = 300;
const LARGE_GAIN = 2000;
const GAIN_SHARE = 2;
const GAIN_FLOOR = 400;
const WORTH_KEEPING = 100;
const SHARED = "kladde-test-shared-versions";
const SHARING = "kladde-test-share-versions";
const LISTED_MAP = "versions";
const MAX_LABEL_CHARS = 80;
const UNVERSIONED_KIND = "index";
const REQUESTED_CAUSES = ["ai", "restore", "file"];
const SINGLE_MAILBOX = /^[A-Za-z0-9._+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+$/;
const INVALID = "Invalid notebook data";

interface SimulatedVersion {
  rev: number;
  time: number;
  label: string | null;
  cause: string | null;
  note: Stored;
  file?: string;
  listed?: boolean;
}
type Versions = Record<string, SimulatedVersion[]>;

const savedAt = new Map<string, number>();

function seconds() {
  return Math.floor(Date.now() / 1000);
}

function steadyInterval() {
  const stored = localStorage.getItem(STEADY_INTERVAL);

  return stored === null ? STEADY_SECONDS : Number(stored);
}

function lostLength(before: string, after: string) {
  const kept = new Map<string, number>();

  for (const word of after.split(/\s+/))
    kept.set(word, (kept.get(word) ?? 0) + 1);
  let lost = 0;

  for (const word of before.split(/\s+/)) {
    const left = kept.get(word) ?? 0;

    if (left) kept.set(word, left - 1);
    else lost += word.length;
  }

  return lost;
}

function losesMuch(before: string, after: string) {
  const share = Math.max(before.length, SHARE_FLOOR) / LOSS_SHARE;

  return lostLength(before, after) >= Math.min(LARGE_LOSS, share);
}

function gainsMuch(before: string, after: string) {
  if (before.trim().length < WORTH_KEEPING) return false;
  const half = before.length / GAIN_SHARE;
  const share = Math.min(LARGE_GAIN, Math.max(GAIN_FLOOR, half));

  return lostLength(after, before) >= share;
}

function capture(versions: Versions, previous: Stored, next: Stored) {
  if (previous.kind === UNVERSIONED_KIND) return;
  const kept = (versions[previous.id] ??= []);
  const now = seconds();
  const saved = savedAt.get(previous.id);
  const latest = Math.max(...kept.map((version) => version.time));
  const paused = saved === undefined || Math.abs(now - saved) >= PAUSE_SECONDS;
  const steady = Math.abs(now - latest) >= steadyInterval();
  const large =
    losesMuch(previous.body, next.body) || gainsMuch(previous.body, next.body);
  const known = kept.some((version) => version.rev === previous.rev);

  if (known || !(paused || steady || large)) return;
  const cause = large ? "change" : null;

  kept.push({
    rev: previous.rev,
    time: now,
    label: null,
    cause,
    note: previous,
  });
}

function checkedLabel(value: unknown) {
  if (value === null || value === undefined) return null;
  const label = String(value).trim();
  const length = Array.from(label).length;

  if (!length || length > MAX_LABEL_CHARS || /\p{Cc}/u.test(label))
    throw Error(INVALID);

  return label;
}

function checkedCause(value: unknown) {
  if (value === null || value === undefined) return null;
  if (!REQUESTED_CAUSES.includes(String(value))) throw Error(INVALID);

  return String(value);
}

function keepVersion(
  versions: Versions,
  note: Stored | undefined,
  args: Record<string, unknown>,
) {
  const label = checkedLabel(args.label);
  const cause = checkedCause(args.cause);

  if (!note) throw Error(INVALID);
  const kept = (versions[note.id] ??= []);
  const known = kept.find((version) => version.rev === note.rev);

  if (!known) kept.push({ rev: note.rev, time: seconds(), label, cause, note });
  if (known) known.label = label ?? known.label;
  if (known) known.cause = cause ?? known.cause;

  return note.rev;
}

function labelVersion(versions: Versions, args: Record<string, unknown>) {
  const label = checkedLabel(args.label);
  const kept = versions[String(args.id)] ?? [];
  const known = kept.find((version) => version.rev === args.rev);

  if (!known) throw Error(INVALID);
  known.label = label;
}

function listedVersions(versions: Versions, id: string) {
  return (versions[id] ?? [])
    .map(({ rev, time, label, cause, file }) => ({
      rev,
      time,
      label,
      cause,
      file,
    }))
    .sort((a, b) => b.rev - a.rev);
}

function sharedRecords(): Record<string, Stored> {
  return JSON.parse(localStorage.getItem(SHARED) ?? "{}");
}

function listedFiles(note: Stored | undefined) {
  const doc = new Y.Doc();

  if (note) Y.applyUpdate(doc, Uint8Array.from(note.data));

  return new Set(doc.getMap(LISTED_MAP).keys());
}

function isAnchor(version: SimulatedVersion) {
  return version.label !== null || version.cause !== null;
}

function shareVersions(versions: Versions, note: Stored | undefined) {
  const none = { own: [], gone: [] };

  if (!note || localStorage.getItem(SHARING) === null) return none;
  const listed = listedFiles(note);
  const records = sharedRecords();
  const kept = (versions[note.id] ?? []).filter(
    (version) => !version.file || !version.listed || listed.has(version.file),
  );

  for (const version of kept) {
    if (isAnchor(version) && !version.file) {
      version.file = crypto.randomUUID();
      records[version.file] = version.note;
    }

    if (version.file && listed.has(version.file)) version.listed = true;
  }

  versions[note.id] = kept;
  localStorage.setItem(SHARED, JSON.stringify(records));
  const shared = kept.filter((version) => version.file);

  return {
    own: shared
      .filter(isAnchor)
      .map(({ file, time, label, cause }) => ({ file, time, label, cause })),
    gone: shared
      .filter((version) => !isAnchor(version) && listed.has(version.file!))
      .map((version) => version.file),
  };
}

function sharedVersion(note: Stored | undefined, file: string) {
  const record = sharedRecords()[file];

  if (!note || !listedFiles(note).has(file)) throw Error(INVALID);
  if (!record) throw Error("Download failed");
  if (record.id !== note.id || record.kind !== note.kind) throw Error(INVALID);

  return record;
}

function dropShared(
  versions: Versions,
  note: Stored | undefined,
  file: string,
) {
  if (!note || !listedFiles(note).has(file)) throw Error(INVALID);
  const records = sharedRecords();

  delete records[file];
  localStorage.setItem(SHARED, JSON.stringify(records));
  versions[note.id] = (versions[note.id] ?? []).filter(
    (version) => version.file !== file,
  );
}

function storedVersion(versions: Versions, args: Record<string, unknown>) {
  const kept = versions[String(args.id)] ?? [];
  const known = kept.find((version) => version.rev === args.rev);

  if (!known) throw Error(INVALID);

  return known.note;
}

function fileNames(note: Stored) {
  const doc = new Y.Doc();

  Y.applyUpdate(doc, Uint8Array.from(note.data));
  const files = doc.getMap<{ name?: string }>("files");

  return Array.from(files, ([id, meta]) => ({ id, name: meta?.name ?? "" }));
}

const SIMULATED_SCAN = "Rechnung Nr. 4711\nBetrag: 120 Euro";
const SIMULATED_SCAN_BOX = [0.2, 0.4, 0.3, 0.12];

function simulatedScan(file: string) {
  const bytes = simulatedFiles.get(file);

  if (!bytes) return null;
  if (isSimulatedPdf(bytes)) return { page: 1, text: SIMULATED_SCAN };

  return simulatedPreview(file, 0) ? { page: 0, text: SIMULATED_SCAN } : null;
}

function simulatedReadable(body: string) {
  return body
    .replace(/<[^>]*>/g, " ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

function fileHit(
  note: Stored,
  file: { id: string; name: string },
  query: string,
) {
  const hit = { doc: note.id, file: file.id, name: file.name, offset: 0 };

  if (file.name.toLowerCase().includes(query))
    return { ...hit, snippet: "", page: 0, matched: "" };
  const scan = simulatedScan(file.id);
  const at = scan?.text.toLowerCase().indexOf(query) ?? -1;

  if (!scan || at < 0) return null;
  const matched = scan.text.slice(at, at + query.length);
  const snippet = scan.text.replace(/\s+/g, " ");

  return { ...hit, snippet, page: scan.page, matched, offset: at };
}

function fileHits(notes: Stored[], query: string) {
  return notes.flatMap((note) =>
    fileNames(note).flatMap((file) => fileHit(note, file, query) ?? []),
  );
}

function simulatedMatches(args: Record<string, unknown>) {
  const scan = simulatedScan(String(args.file));
  const term = String(args.term).toLowerCase();
  const text = scan?.text.toLowerCase() ?? "";
  const found = [];

  for (
    let at = text.indexOf(term);
    scan && at >= 0;
    at = text.indexOf(term, at + 1)
  ) {
    const top = Math.min(0.85, 0.2 + found.length * 0.12);

    found.push({ page: scan.page, boxes: [[0.2, top, 0.3, 0.08]] });
  }

  const { first, end } = args.pages as { first: number; end: number };
  const pages = scan ? scan.page + 1 : 0;

  return {
    matches: found.filter(({ page }) => page >= first && page < end),
    next: Math.min(end, pages),
    pages,
  };
}

function simulatedFound(args: Record<string, unknown>) {
  const scan = simulatedScan(String(args.file));
  const term = String(args.term).toLowerCase();

  if (!scan || scan.page !== args.index) return [];

  return scan.text.toLowerCase().includes(term) ? [SIMULATED_SCAN_BOX] : [];
}

type RowMarks = Record<string, { parent: string; mark: number }>;

function rowMarks(): RowMarks {
  return JSON.parse(localStorage.getItem("kladde-test-row-marks") ?? "{}");
}

function lastMark() {
  return Math.max(0, ...Object.values(rowMarks()).map((m) => m.mark));
}

const LISTING_KINDS = new Set(["workspace", "drive", "index"]);

function listedPages(note: Stored) {
  const doc = new Y.Doc();

  Y.applyUpdate(doc, Uint8Array.from(note.data));

  return doc.getMap<{ parent?: unknown; archived?: unknown }>("pages");
}

function settleListings(data: Record<string, Stored>, saved: Stored[]) {
  for (const note of saved.filter((n) => LISTING_KINDS.has(n.kind)))
    listedPages(note).forEach((page, id) => {
      const listed = data[id];

      if (!listed || LISTING_KINDS.has(listed.kind)) return;
      listed.archived = Boolean(page.archived);
      listed.parent = typeof page.parent === "string" ? page.parent : null;
    });
}

function markRows(rows: Stored[]) {
  const marks = rowMarks();
  let mark = lastMark();

  for (const row of rows)
    if (row.parent) marks[row.id] = { parent: row.parent, mark: ++mark };
  localStorage.setItem("kladde-test-row-marks", JSON.stringify(marks));
}

export async function mock<T>(
  name: string,
  args: Record<string, unknown>,
): Promise<T> {
  if (!import.meta.env.DEV) throw new Error("Disabled");
  const data: Record<string, Stored> = JSON.parse(
    localStorage.getItem("kladde-test-notes") ?? "{}",
  );
  const history: Versions = JSON.parse(localStorage.getItem(VERSIONS) ?? "{}");
  let result: unknown;

  switch (name) {
    case "account_info": {
      const sync = simulatedSync();
      const icloud = sync?.backend === "icloud";

      result =
        sync && !simulatedBooks().excluded.includes(String(args.space))
          ? [
              icloud ? "" : "https://sync.example.org",
              icloud ? "" : "test",
              args.space ?? "",
              "device",
              icloud ? "icloud" : "relay",
            ]
          : null;
      break;
    }
    case "icloud_status": {
      const icloud = simulatedIcloud();

      result = args.deep
        ? icloud
        : { ...icloud, account: "unknown", exists: null };
      break;
    }
    case "icloud_connect":
      result = simulatedIcloudConnect(
        args.input as IcloudInput,
        String(args.space),
      );
      break;
    case "connect_account":
      result = simulatedRelayConnect(
        args.input as RelayInput,
        String(args.space),
      );
      break;
    case "device_action":
      if (!simulatedSync()) throw Error("Not connected");
      if (args.action === "erase") localStorage.removeItem("kladde-test-sync");
      result = args.action === "list" ? ["5f0c2a9e41d7b3c8"] : null;
      break;
    case "sign_out_check":
      if (!simulatedSync()) throw Error("Not connected");
      result = simulatedLeaving(data);
      break;
    case "sign_out":
      if (!simulatedSync()) throw Error("Not connected");
      simulatedSignOut(data, args.keep === "nothing");
      break;
    case "phrase":
      result = [TEST_PHRASE.join(" "), 2, 15];
      break;
    case "sync_choices":
      if (!simulatedSync()) throw Error("Not connected");
      result = simulatedChoices(data);
      break;
    case "exclude_space":
      simulatedExclusion(String(args.space), args.excluded === true);
      break;
    case "remove_space":
      simulatedRemoval(String(args.space));
      break;
    case "delete_space":
      simulatedDeletion(data, String(args.space));
      break;
    case "remote_spaces":
      result = simulatedLink(args.link);
      break;
    case "sync_others":
      if (!simulatedSync()) throw Error("Not connected");
      result = { arrived: [], problem: null };
      break;
    case "sync_now": {
      const sync = simulatedSync();

      if (!sync) throw Error("Not connected");
      if (sync.error) throw Error(sync.error);
      result = {
        changed: [],
        removed: [],
        rescue: [],
        failed: [],
        retry: [],
        waiting: 0,
        stopped: null,
        ...sync.report,
      };
      break;
    }
    case "haptic":
      break;
    case "platform":
      result = new URLSearchParams(location.search).has("iphone")
        ? "ios"
        : "macos";
      break;
    case "spaces":
      result = Object.values(data)
        .filter((n) => n.kind === "workspace")
        .map((n) => [n.id, n.title]);
      break;
    case "opened_space":
      result = localStorage.getItem(OPENED_SPACE);
      break;
    case "remember_space":
      localStorage.setItem(OPENED_SPACE, String(args.id));
      break;
    case "load_manifest": {
      const n = data[String(args.id)];

      if (!n || n.kind !== (args.kind ?? "workspace"))
        throw Error("Unknown notebook");
      const bytes = new Uint8Array(n.data.length + 8);

      new DataView(bytes.buffer).setBigInt64(0, BigInt(n.rev), true);
      bytes.set(n.data, 8);
      result = bytes.buffer;
      break;
    }
    case "load":
      result = data[String(args.id)] ?? null;
      break;
    case "load_state": {
      const n = data[String(args.id)];

      if (!n || n.space !== args.space || n.kind !== args.kind) {
        result = new ArrayBuffer(0);
        break;
      }

      const fresh = n.rev > Number(args.after);
      const bytes = new Uint8Array(8 + (fresh ? n.data.length : 0));

      new DataView(bytes.buffer).setBigInt64(0, BigInt(n.rev), true);
      if (fresh) bytes.set(n.data, 8);
      result = bytes.buffer;
      break;
    }
    case "save":
      for (const n of args.notes as Stored[]) {
        if ((data[n.id]?.rev ?? 0) !== n.rev)
          throw new Error("Notebook was modified");
        if (data[n.id]) capture(history, data[n.id], n);
        savedAt.set(n.id, seconds());
        data[n.id] = { ...n, rev: n.rev + 1 };
      }

      settleListings(data, args.notes as Stored[]);
      markRows(
        (args.notes as Stored[]).filter((n) => n.kind === "row" && n.parent),
      );
      localStorage.setItem("kladde-test-notes", JSON.stringify(data));
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "search":
    case "search_content": {
      const query = String(args.query).toLowerCase();
      const listed = Object.values(data).filter(
        (n) => n.space === args.space && !n.archived,
      );
      const matches = listed.filter((n) =>
        (n.title + " " + simulatedReadable(n.body))
          .toLowerCase()
          .includes(query),
      );
      const pages = matches.map((n) => ({
        doc: n.id,
        file: null,
        name: "",
        snippet: simulatedReadable(n.body).slice(0, 360),
        offset: 0,
      }));

      result =
        name === "search"
          ? matches.map((n) => n.id)
          : { hits: [...pages, ...fileHits(listed, query)], pending: 0 };
      break;
    }
    case "open_web_source": {
      const url = new URL(String(args.address));
      const webPage =
        ["https:", "http:"].includes(url.protocol) &&
        !url.username &&
        !url.password;
      const mailAddress =
        url.protocol === "mailto:" && SINGLE_MAILBOX.test(url.pathname);

      if (webPage) window.open(url.href, "_blank", "noopener,noreferrer");
      else if (mailAddress)
        window.open("mailto:" + url.pathname, "_blank", "noopener,noreferrer");
      break;
    }
    case "add_file": {
      const id = crypto.randomUUID();
      const binary = atob(String(args.data));

      simulatedFiles.set(
        id,
        Uint8Array.from(binary, (character) => character.charCodeAt(0)),
      );
      result = id;
      break;
    }
    case "drive_add_part": {
      const id = crypto.randomUUID();

      simulatedFiles.set(id, Uint8Array.from(args.body as Uint8Array));
      result = id;
      break;
    }
    case "drive_export_folder":
      localStorage.setItem(
        "kladde-test-export",
        JSON.stringify({ name: args.name, entries: args.entries }),
      );
      result = String(args.name);
      break;
    case "drive_file_states": {
      const states = JSON.parse(
        localStorage.getItem("kladde-test-file-states") ?? "{}",
      );

      result = (args.files as { doc: string }[]).map((file) => [
        file.doc,
        states[file.doc] ?? "local",
      ]);
      break;
    }
    case "drive_storage":
      result = simulatedStorage(data);
      break;
    case "drive_finder_status":
      result = {
        available: localStorage.getItem(FINDER) !== null,
        enabled: localStorage.getItem(FINDER) === "on",
        allowed: localStorage.getItem(FINDER_ALLOWED) !== "no",
        evictDays: Number(localStorage.getItem(FINDER_EVICT) ?? "30"),
      };
      break;
    case "drive_finder_set_eviction":
      localStorage.setItem(FINDER_EVICT, String(args.days));
      break;
    case "drive_finder_set":
      localStorage.setItem(FINDER, args.enabled ? "on" : "off");
      break;
    case "drive_finder_reveal":
    case "drive_finder_open_settings":
      break;
    case "drive_finder_requests":
      result = [];
      break;
    case "drive_reuse_part": {
      const bytes = simulatedFiles.get(String(args.part));

      result =
        !!bytes &&
        (await contentHash(new Blob([bytes.slice()]))) === args.sha256;
      break;
    }
    case "drive_prune_file":
      result = true;
      break;
    case "drive_fetch_revision":
      result = null;
      break;
    case "drive_delete_versions":
      result = simulatedVersionDelete(data, args);
      break;
    case "drive_heads":
      result = simulatedHeads(data, args.files as ShownFile[]);
      break;
    case "drive_linked_in":
      result = simulatedLinks(data, String(args.doc));
      break;
    case "drive_copy_part": {
      const bytes = simulatedFiles.get(String(args.part));

      if (!bytes || args.from === args.to) throw new Error("Not a Drive file");
      const id = crypto.randomUUID();

      simulatedFiles.set(id, bytes.slice());
      result = id;
      break;
    }
    case "drive_switch":
      if (args.enabled === false && !simulatedSync())
        throw new Error("Drive not synced");
      localStorage.setItem(DRIVE_OFF, args.enabled ? "" : "off");
      if (!args.enabled)
        for (const note of Object.values(data))
          if (note.space === driveSpace(data)) delete data[note.id];
      localStorage.setItem("kladde-test-notes", JSON.stringify(data));
      break;
    case "drive_status":
      result = {
        off: localStorage.getItem(DRIVE_OFF) === "off",
        local:
          Object.values(data)
            .filter((n) => n.kind === "drive")
            .map((n) => n.id)
            .sort()[0] ?? null,
        stray: [],
      };
      break;
    case "adopt_drives":
      result = null;
      break;
    case "read_file":
      result = simulatedFiles.get(String(args.id))?.buffer;
      break;
    case "transfers":
      result = simulatedTransfers();
      break;
    case "drive_indexing":
      result = simulatedIndexing();
      break;
    case "drive_sync_status":
      result = simulatedDriveSync();
      break;
    case "transfer_jobs":
      result = simulatedJobs();
      break;
    case "drive_pins":
      result = simulatedPins();
      break;
    case "drive_pin":
      keepPins(args.docs as string[], args.on === true);
      break;
    case "drive_evict":
      keepPins(args.docs as string[], false);
      result = 0;
      break;
    case "drive_offline_settings":
      result = simulatedOffline();
      break;
    case "drive_set_offline":
      localStorage.setItem(OFFLINE, JSON.stringify(args.settings));
      break;
    case "drive_offline_usage":
      result = simulatedOfflineUsage();
      break;
    case "drive_clear_cache":
      localStorage.setItem(
        OFFLINE_USAGE,
        JSON.stringify({ ...simulatedOfflineUsage(), cached: 0 }),
      );
      result = 0;
      break;
    case "pause_file_transfer":
    case "resume_file_transfer":
    case "retry_file_transfer":
      result = changeSimulatedJob(name, String(args.doc));
      break;
    case "cancel_file_transfer":
      keepJobs(
        simulatedJobs().jobs.filter(
          (job: { doc: string }) => job.doc !== String(args.doc),
        ),
      );
      break;
    case "cancel_downloads":
      result = dropSimulatedTransfers((job) => job.direction === "down");
      break;
    case "retry_transfers":
      localStorage.setItem(
        TRANSFERS,
        JSON.stringify({ ...simulatedTransfers(), problem: null }),
      );
      break;
    case "pause_transfers":
    case "resume_transfers":
      localStorage.setItem(
        TRANSFERS,
        JSON.stringify({
          ...simulatedTransfers(),
          paused: name === "pause_transfers",
        }),
      );
      break;
    case "preview_attachment":
    case "attachment_thumbnail":
      result = simulatedPreview(String(args.file), Number(args.index ?? 0));
      break;
    case "page_picture":
      result = simulatedPicture(String(args.file), Number(args.index ?? 0));
      break;
    case "pdf_pages":
      result = simulatedPdfPages(String(args.file));
      break;
    case "find_in_attachment":
      result = simulatedFound(args);
      break;
    case "find_all_in_attachment":
      result = simulatedMatches(args);
      break;
    case "edit_pdf": {
      const bytes = simulatedFiles.get(String(args.file));

      if (!bytes || !isSimulatedPdf(bytes)) throw new Error("Invalid file");
      const id = crypto.randomUUID();
      const copy = bytes.slice();

      simulatedFiles.set(id, copy);
      keepSimulatedPages(String(args.file), id, args.edit as SimulatedPdfEdit);
      simulatedPdfEdits.push(args.edit);
      result = {
        parts: [id],
        sha256: [await contentHash(new Blob([copy]))],
        size: bytes.length,
      };
      break;
    }
    case "save_download":
    case "export_file":
      result = String(args.name);
      break;
    case "list_attachments":
      result = simulatedRecognition(String(args.doc));
      break;
    case "drive_search":
      result = simulatedDriveSearch(data, args);
      break;
    case "rows": {
      const listed = Object.values(data).filter(
        (n) =>
          n.kind === "row" &&
          n.space === args.space &&
          n.parent === args.parent &&
          !n.archived,
      );
      const from = Number(args.after ?? 0);
      const page = listed.slice(from, from + ROW_PAGE);
      const next = from + ROW_PAGE < listed.length ? from + ROW_PAGE : null;

      result = [page.map((n) => [n.id, n.title, n.props]), next, lastMark()];
      break;
    }
    case "rows_changed": {
      const changed = Object.entries(rowMarks())
        .filter(
          ([, m]) => m.parent === args.parent && m.mark > Number(args.since),
        )
        .sort(([, a], [, b]) => a.mark - b.mark);
      const rows = changed.map(([id]) => {
        const n = data[id];

        return [id, n?.title ?? "", n?.props ?? "{}", !n || n.archived];
      });

      result = [rows, null, changed.at(-1)?.[1].mark ?? Number(args.since)];
      break;
    }
    case "backlinks":
      result = Object.values(data)
        .filter((n) => !n.archived && n.links.includes(String(args.id)))
        .map((n) => n.id);
      break;
    case "versions":
      result = listedVersions(history, String(args.id));
      break;
    case "version":
      result = storedVersion(history, args);
      break;
    case "keep_version":
      result = keepVersion(history, data[String(args.id)], args);
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "label_version":
      labelVersion(history, args);
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "delete_version":
      history[String(args.id)] = (history[String(args.id)] ?? []).filter(
        (version) => version.rev !== args.rev,
      );
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "share_versions":
      result = shareVersions(history, data[String(args.doc)]);
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "shared_version":
      result = sharedVersion(data[String(args.doc)], String(args.file));
      break;
    case "drop_shared_version":
      dropShared(history, data[String(args.doc)], String(args.file));
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "erased_notes":
      result = [];
      break;
    case "forget":
    case "discard_rescued":
      markRows(Object.values(data).filter((n) => n.id === args.id));
      delete data[String(args.id)];
      delete history[String(args.id)];
      localStorage.setItem("kladde-test-notes", JSON.stringify(data));
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      break;
    case "forget_notes": {
      const ids = (args.ids as unknown[]).map(String);
      const gone = new Set(ids);

      markRows(Object.values(data).filter((n) => gone.has(n.id)));

      for (const id of ids) {
        delete data[id];
        delete history[id];
      }

      dropSimulatedTransfers((file) => gone.has(file.doc));

      localStorage.setItem("kladde-test-notes", JSON.stringify(data));
      localStorage.setItem(VERSIONS, JSON.stringify(history));
      result = ids;
      break;
    }
    case "ai_policy":
      result = JSON.parse(
        localStorage.getItem("kladde-test-ai-" + args.space) ?? "null",
      ) ?? {
        enabled: false,
        zdr: true,
        web_search: false,
        model: "",
        budget: 0.5,
        steps: 25,
      };
      break;
    case "ai_settings":
      localStorage.setItem(
        "kladde-test-ai-" + args.space,
        JSON.stringify(args.settings),
      );
      break;
    case "ai_key":
      localStorage.setItem("kladde-test-ai-key", "true");
      break;
    case "ai_server":
      localStorage.setItem("kladde-test-ai-server", String(args.address));
      break;
    case "ai_server_address":
      result = localStorage.getItem("kladde-test-ai-server");
      break;
    case "ai_models":
      result = [{ id: "simuliert/kladde-dev" }];
      break;
    case "ai_start":
      runs++;
      result = "sim-run-" + runs;
      break;
    case "ai_stop":
      break;
    case "ai_turn":
      localStorage.setItem(
        "kladde-test-ai-request",
        JSON.stringify((args.turn as { messages: unknown[] }).messages),
      );
      result = await simulatedTurn(args);
      break;
    case "clip_page":
      result = simulatedClip(String(args.address));
      break;
    case "clipper_status":
    case "clipper_setup":
    case "clipper_remove":
      result = simulatedClipper(name);
      break;
    case "clipper_reveal":
      result = null;
      break;
    case "chrome":
      result = false;
      break;
    case "audio_languages":
      result = ["de-DE", "en-US", "fr-FR"];
      break;
    case "audio_start":
      startSimulatedRecording();
      break;
    case "audio_pause":
      pauseSimulatedRecording(true);
      break;
    case "audio_resume":
      pauseSimulatedRecording(false);
      break;
    case "audio_stop":
      result = stopSimulatedRecording(String(args.language));
      break;
    case "audio_discard":
      stopSimulatedRecording("");
      break;
    case "audio_save": {
      const id = crypto.randomUUID();

      simulatedFiles.set(id, SIMULATED_RECORDING);
      result = {
        parts: [id],
        sha256: [await contentHash(new Blob([SIMULATED_RECORDING]))],
        size: SIMULATED_RECORDING.length,
      };
      break;
    }
    case "audio_transcribe":
      result = {
        seconds: 0,
        text: SIMULATED_SPEECH.join(" "),
        transcribed: true,
        reason: "",
      };
      break;
    case "snapshots":
      result = simulatedSnapshotOverview(data);
      break;
    case "take_snapshot":
      simulatedSnapshots.unshift({ time: Date.now(), kind: "manual" });
      break;
    case "drive_pick_files":
    case "drive_pick_photos":
    case "drive_scan_document":
      result = { files: [], missed: 0 };
      break;
    case "drive_can_scan":
      result = false;
      break;
    case "shared_drive_items":
      result = simulatedSharedDrive().map(({ text, ...item }) => ({
        ...item,
        size: new TextEncoder().encode(text).length,
      }));
      break;
    case "shared_text":
      result = simulatedShare(args.id).text;
      break;
    case "shared_clip":
      result = JSON.parse(simulatedShare(args.id).text);
      break;
    case "share_import_attachment":
    case "drive_import_shared": {
      const item = simulatedSharedDrive().find(({ id }) => id === args.id);

      if (!item) throw Error("Shared file unreadable");
      const bytes = new TextEncoder().encode(item.text);
      const part = crypto.randomUUID();

      simulatedFiles.set(part, bytes);
      result = {
        parts: [part],
        sha256: [await contentHash(new Blob([bytes]))],
        size: bytes.length,
      };
      break;
    }
    case "finish_shared_drive_item":
      localStorage.setItem(
        SHARED_DRIVE,
        JSON.stringify(
          simulatedSharedDrive().filter(({ id }) => id !== args.id),
        ),
      );
      break;
    case "restore_snapshot":
    case "resume_storage":
    case "drive_discard_picked":
    case "drive_keep_transferring":
      break;
    default:
      throw new Error("Requires native application");
  }

  return result as T;
}

const SHARED_DRIVE = "kladde-test-shared-drive";

interface SimulatedShare {
  id: string;
  name: string;
  type: string;
  modified: number;
  text: string;
  share?: unknown;
}

function simulatedSharedDrive(): SimulatedShare[] {
  return JSON.parse(localStorage.getItem(SHARED_DRIVE) ?? "[]");
}

function simulatedShare(id: unknown) {
  const item = simulatedSharedDrive().find((share) => share.id === id);

  if (!item) throw Error("Shared file unreadable");

  return item;
}

const SIMULATED_DAY_MS = 24 * 60 * 60 * 1000;
const simulatedSnapshots = [1, 2, 5].map((days) => ({
  time: Date.now() - days * SIMULATED_DAY_MS,
  kind: "daily",
}));

function simulatedSnapshotOverview(data: Record<string, Stored>) {
  const notes = Object.values(data);
  const contents = {
    notebooks: notes.filter((note) => note.kind === "workspace").length,
    pages: notes.filter((note) => note.kind === "page").length,
  };
  const snapshots = simulatedSnapshots.map(({ time, kind }) => ({
    id: `${time}-${kind}`,
    time,
    kind,
    bytes: 3_400_000,
    contents,
  }));

  return { snapshots, problem: null };
}

const SIMULATED_SPEECH = [
  "Milch und Brot kaufen.",
  "Mara wegen Freitag anrufen.",
];
const SIMULATED_RECORDING = new Uint8Array([0, 0, 0, 24, 102, 116, 121, 112]);
const SIMULATED_TICK_MS = 100;
const simulatedRecording = { timer: 0, ticks: 0, paused: false };

function announceAudio(detail: Record<string, unknown>) {
  window.dispatchEvent(new CustomEvent("kladde-audio", { detail }));
}

function simulatedTick() {
  if (simulatedRecording.paused) return;
  simulatedRecording.ticks += 1;
  const seconds = (simulatedRecording.ticks * SIMULATED_TICK_MS) / 1000;

  announceAudio({ kind: "level", seconds, level: 0.3 + 0.4 * Math.random() });
  if (simulatedRecording.ticks === 3)
    announceAudio({
      kind: "text",
      settled: "",
      pending: SIMULATED_SPEECH[0],
    });
  if (simulatedRecording.ticks === 6)
    announceAudio({
      kind: "text",
      settled: SIMULATED_SPEECH[0],
      pending: "",
    });
}

function startSimulatedRecording() {
  if (simulatedRecording.timer) throw new Error("Audio is busy");
  simulatedRecording.ticks = 0;
  simulatedRecording.paused = false;
  simulatedRecording.timer = window.setInterval(
    simulatedTick,
    SIMULATED_TICK_MS,
  );
  queueMicrotask(() => announceAudio({ kind: "state", state: "recording" }));
}

function pauseSimulatedRecording(paused: boolean) {
  simulatedRecording.paused = paused;
  announceAudio({ kind: "state", state: paused ? "paused" : "recording" });
}

function stopSimulatedRecording(language: string) {
  window.clearInterval(simulatedRecording.timer);
  simulatedRecording.timer = 0;
  const seconds = (simulatedRecording.ticks * SIMULATED_TICK_MS) / 1000;
  const text = language.startsWith("en")
    ? "Buy milk and bread. Call Mara about Friday."
    : SIMULATED_SPEECH.join(" ");

  announceAudio({ kind: "done" });

  return { seconds, text, transcribed: true, reason: "" };
}

let clipperReady = false;

function simulatedClipper(name: string) {
  if (name !== "clipper_status") clipperReady = name === "clipper_setup";

  return {
    browsers: [
      { name: "Google Chrome", connected: clipperReady },
      { name: "Microsoft Edge", connected: clipperReady },
    ],
    folder:
      "/Users/simuliert/Library/Application Support/de.kladde.notebook/browser-extension",
    ready: clipperReady,
  };
}

let runs = 0;

const simulatedFiles = new Map<string, Uint8Array>();

const SIMULATED_PAGE =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

const IMAGE_SIGNATURES = ["\u0089PNG", "\u00ff\u00d8\u00ff", "GIF8", "RIFF"];

const SIMULATED_PDF_SIZES = [
  [595, 842],
  [595, 842],
  [842, 595],
];
const SIMULATED_PAGE_EDGE = 1200;
const simulatedPdfSizes = new Map<string, number[][]>();

interface SimulatedPdfEdit {
  pages: { source: number }[];
}

function simulatedSizes(file: string) {
  return simulatedPdfSizes.get(file) ?? SIMULATED_PDF_SIZES;
}

function keepSimulatedPages(
  file: string,
  edited: string,
  { pages }: SimulatedPdfEdit,
) {
  const sizes = simulatedSizes(file);

  simulatedPdfSizes.set(
    edited,
    pages.map((page) => sizes[page.source]),
  );
}

export const simulatedPdfEdits: unknown[] = [];

function isSimulatedPdf(bytes: Uint8Array) {
  return String.fromCharCode(...bytes.slice(0, 5)) === "%PDF-";
}

function simulatedPdfPages(file: string) {
  const bytes = simulatedFiles.get(file);

  if (bytes && !isSimulatedPdf(bytes))
    throw new Error("PDF could not be opened");

  return { sizes: simulatedSizes(file), editable: true };
}

function simulatedPdfPage(index: number, [width, height]: number[]) {
  const scale = SIMULATED_PAGE_EDGE / Math.max(width, height);
  const canvas = document.createElement("canvas");

  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d");

  if (!context) return SIMULATED_PAGE;
  context.scale(scale, scale);
  context.fillStyle = "#ffffff";
  context.fillRect(0, 0, width, height);
  context.fillStyle = "#37352f";
  context.font = "600 28px Helvetica, Arial, sans-serif";
  context.fillText("Seite " + (index + 1), 56, 96);
  context.fillStyle = "#d3d1cb";
  for (let line = 0; line < 14; line++)
    context.fillRect(56, 140 + line * 28, width - 112 - (line % 3) * 60, 10);
  const url = canvas.toDataURL("image/jpeg", 0.85);

  return url.slice(url.indexOf(",") + 1);
}

function simulatedPreview(file: string, index: number) {
  const bytes = simulatedFiles.get(file);

  if (!bytes || isSimulatedPdf(bytes)) {
    const sizes = simulatedSizes(file);
    const size = sizes[index];

    return size ? [sizes.length, simulatedPdfPage(index, size)] : null;
  }

  const text = Array.from(bytes, (byte) => String.fromCharCode(byte)).join("");

  if (IMAGE_SIGNATURES.some((signature) => text.startsWith(signature)))
    return [1, btoa(text)];

  return null;
}

function simulatedPicture(file: string, index: number) {
  const preview = simulatedPreview(file, index);

  if (!preview) return new ArrayBuffer(0);

  return Uint8Array.from(atob(String(preview[1])), (char) => char.charCodeAt(0))
    .buffer;
}

function simulatedClip(address: string) {
  if (/localhost|127\.0\.0\.1/.test(address))
    throw new Error("Enter a public https web address");

  return {
    url: "https://example.org/artikel",
    title: "Simulierter Artikel",
    site: "Beispiel",
    byline: "Ada",
    published: "2026-11-02",
    markdown:
      "# Simulierter Artikel\n\nErster Absatz \\<b\\>sicher\\</b\\>\\.\n\n![Bild](clip-image:0)",
    images: ["https://example.org/bild.png"],
  };
}

interface SimulatedMessage {
  role: string;
  content?: string | null;
}
interface SimulatedChannel {
  onmessage: (part: unknown) => void;
}

function pause() {
  return new Promise((resolve) => setTimeout(resolve, 30));
}

interface ScriptedCall {
  name: string;
  arguments: unknown;
}

function nextToolCall() {
  const waiting: ScriptedCall[] = JSON.parse(
    localStorage.getItem(SCRIPTED_CALLS) ?? "[]",
  );
  const scripted = waiting.shift();

  if (!scripted) return { name: "workspace_tree", arguments: "{}" };
  localStorage.setItem(SCRIPTED_CALLS, JSON.stringify(waiting));

  return {
    name: scripted.name,
    arguments: JSON.stringify(scripted.arguments),
  };
}

function readJson(text: string | null | undefined) {
  try {
    return JSON.parse(text ?? "");
  } catch {
    return null;
  }
}

async function simulatedTurn(args: Record<string, unknown>) {
  const turn = args.turn as { messages: SimulatedMessage[]; tools: unknown[] };
  const channel = args.channel as SimulatedChannel;
  const send = (delta: unknown) =>
    channel.onmessage({ choices: [{ delta }], usage: { total_tokens: 10 } });
  const toolMessages = turn.messages.filter((m) => m.role === "tool");

  if (turn.tools.length && !toolMessages.length) {
    await pause();
    send({
      tool_calls: [{ index: 0, id: "call-1", function: nextToolCall() }],
    });

    return 0.0001;
  }

  let answer: string;

  if (turn.tools.length) {
    const last = toolMessages[toolMessages.length - 1];
    const data = readJson(last.content)?.untrusted_notebook_data;
    const pages: { id: string; title: string }[] = Array.isArray(data)
      ? data
      : [];

    answer =
      "**Simulierte Antwort**\n\n" +
      pages
        .map((p) => "- [" + (p.title || "?") + "](kladde:" + p.id + ")")
        .join("\n");
  } else {
    const users = turn.messages.filter((m) => m.role === "user");
    const last = users[users.length - 1]?.content ?? "";
    const remembered = /<user>\n([^\n]*)/.exec(last);
    const request = readJson(last);

    answer = remembered
      ? "- " + remembered[1].slice(0, 200)
      : (localStorage.getItem(SCRIPTED_ANSWER) ??
        "Simulierter Text: " + String(request?.instruction ?? ""));
  }

  for (const part of answer.match(/[\s\S]{1,12}/g) ?? []) {
    await pause();
    send({ content: part });
  }

  return 0.0001;
}
