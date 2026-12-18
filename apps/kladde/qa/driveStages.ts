import { keepBoth } from "../src/drive/conflicts";
import {
  addFile,
  addVersion,
  connectDrive,
  openDrive,
} from "../src/drive/drive";
import { fileState, type Revision } from "../src/drive/revisions";
import { restoreVersion } from "../src/drive/versionActions";
import {
  FILE_PART_BYTES,
  contentHash,
  fileBlob,
} from "../src/files/attachments";
import type { Notebook } from "../src/notebook/notebook";
import { command } from "../src/platform/native";
import { syncBook } from "../src/sync/sync";

const NAME = "KLADDE_PRIVATE_DRIVE_CANARY.bin";
const MARKER = "KLADDE_NATIVE_DRIVE_MARKER";
const TYPE = "application/octet-stream";
const SIZE = FILE_PART_BYTES + 4096;
const LABEL_BYTES = 64;
const PATIENCE_MS = 90_000;
const PAUSE_MS = 250;
const FIRST = "first";
const CONFLICT_WORD = "Konflikt";
const LANGUAGE = "de";
const SENT_STATES = ["synced", "cloud"];

type Probe<T> = () => Promise<T | null | undefined | false>;

async function until<T>(probe: Probe<T>, awaited: string): Promise<T> {
  const deadline = Date.now() + PATIENCE_MS;

  for (;;) {
    const found = await probe();

    if (found) return found;
    if (Date.now() > deadline) throw Error("Timed out waiting for " + awaited);
    await new Promise((resolve) => setTimeout(resolve, PAUSE_MS));
  }
}

function labelled(label: string) {
  const bytes = new Uint8Array(SIZE);

  for (let index = 0; index < SIZE; index++) bytes[index] = (index * 31) & 255;
  bytes.set(new TextEncoder().encode(`${MARKER}:${label}:`));

  return new File([bytes], NAME, { type: TYPE });
}

async function quiet(drive: Notebook) {
  const report = await syncBook(drive);

  return !report.stopped && report.waiting === 0 && !report.failed.length;
}

function canaries(drive: Notebook) {
  return [...drive.pages.values()].filter(
    (page) => page.kind === "file" && !page.archived,
  );
}

async function canary(drive: Notebook) {
  return until(async () => {
    await quiet(drive);

    return canaries(drive).find((page) => page.title === NAME);
  }, "the shared Drive file");
}

async function currentOf(drive: Notebook, id: string) {
  const { current } = fileState(await drive.load(id));

  if (!current) throw Error("Drive file without a version");

  return current;
}

async function isUploaded(drive: Notebook, id: string) {
  const { heads } = fileState(await drive.load(id));
  const states = await command<[string, string][]>("drive_file_states", {
    space: drive.id,
    files: heads.map((revision) => ({ doc: id, revision })),
  });

  return (
    states.length === heads.length &&
    states.every(([, state]) => SENT_STATES.includes(state))
  );
}

async function pushed(drive: Notebook, id: string) {
  await until(
    async () => (await quiet(drive)) && (await isUploaded(drive, id)),
    "the Drive upload",
  );
}

async function checkedLabel(drive: Notebook, id: string, revision: Revision) {
  const blob = await fileBlob(drive, await drive.load(id), revision.id, TYPE);

  if (blob.size !== revision.size) throw Error("Drive file size differs");

  for (const [index, expected] of revision.sha256.entries()) {
    const start = index * FILE_PART_BYTES;
    const part = blob.slice(start, start + FILE_PART_BYTES);

    if ((await contentHash(part)) !== expected)
      throw Error("Drive file part differs");
  }

  const head = await blob.slice(0, LABEL_BYTES).text();
  const [marker, label] = head.split(":");

  if (marker !== MARKER) throw Error("Drive file content differs");

  return label;
}

async function currentLabel(drive: Notebook, id: string) {
  return checkedLabel(drive, id, await currentOf(drive, id));
}

async function joinedDrive() {
  const { drive } = await openDrive();

  if (!(await connectDrive(drive))) return drive;

  return (await openDrive()).drive;
}

async function linkedDrive() {
  return (await openDrive()).drive;
}

async function add() {
  const drive = await joinedDrive();
  const item = await addFile(drive, labelled(FIRST), null);

  await pushed(drive, item.id);

  return "drive-added";
}

async function read() {
  const drive = await joinedDrive();
  const { id } = await canary(drive);

  return "drive-read:" + (await currentLabel(drive, id));
}

async function version(device: string) {
  const drive = await linkedDrive();
  const page = canaries(drive).find((one) => one.title === NAME);

  if (!page) throw Error("Shared Drive file missing");
  await addVersion(drive, page.id, labelled(device));

  return "drive-versioned";
}

async function push() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);

  await pushed(drive, id);

  return "drive-pushed";
}

async function conflict() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);
  const state = fileState(await drive.load(id));

  if (state.heads.length !== 2 || !state.current)
    throw Error("Expected two heads, found " + state.heads.length);

  return "conflict:" + state.current.id;
}

async function keep() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);
  const copies = await keepBoth(drive, id, LANGUAGE, CONFLICT_WORD);

  for (const copy of copies) await pushed(drive, copy.id);
  await pushed(drive, id);

  return "drive-kept:" + copies.length;
}

async function resolved() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);
  const files = await until(async () => {
    await quiet(drive);
    const { heads } = fileState(await drive.load(id));

    return (
      heads.length === 1 && canaries(drive).length === 2 && canaries(drive)
    );
  }, "the resolved conflict");
  const labels = [];

  for (const file of files) labels.push(await currentLabel(drive, file.id));

  return "drive-resolved:" + labels.sort().join("+");
}

async function restore() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);
  const { revisions } = fileState(await drive.load(id));
  const first = revisions.find((revision) => revision.base === null);

  if (!first) throw Error("First version missing");
  await restoreVersion(drive, id, first);
  await pushed(drive, id);

  return "drive-restored";
}

async function restored() {
  const drive = await linkedDrive();
  const { id } = await canary(drive);
  const label = await until(async () => {
    await quiet(drive);
    const found = await currentLabel(drive, id);

    return found === FIRST && found;
  }, "the restored version");

  return "drive-current:" + label;
}

async function switchOff() {
  const drive = await linkedDrive();

  await until(() => quiet(drive), "a settled Drive");
  await command("drive_switch", { enabled: false });
  const status = await command<{ off?: boolean }>("drive_status");

  if (status.off !== true) throw Error("Drive still on");

  return "drive-off";
}

const STAGES: Record<string, (device: string) => Promise<string>> = {
  "drive-add": add,
  "drive-read": read,
  "drive-version": version,
  "drive-push": push,
  "drive-conflict": conflict,
  "drive-keep": keep,
  "drive-kept": resolved,
  "drive-restore": restore,
  "drive-restored": restored,
  "drive-off": switchOff,
  "drive-still": restored,
};

export function driveStage(stage: string) {
  return STAGES[stage] ?? null;
}
