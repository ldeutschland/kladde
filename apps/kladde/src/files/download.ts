import { isTauri } from "@tauri-apps/api/core";
import type { T } from "../locale/locale";
import { command, fileBase64 } from "../platform/native";

const NAME_LENGTH = 180;
const EXTENSION = /\.[\p{L}\p{N}]{1,16}$/u;

export function shortenedName(name: string, limit: number) {
  const characters = [...name];

  if (characters.length <= limit) return name;
  const extension = EXTENSION.exec(name)?.[0] ?? "";
  const stem = characters.slice(0, limit - [...extension].length).join("");

  return stem.trimEnd() + extension;
}

export function cleanName(name: string) {
  return shortenedName(name.replace(/[^\p{L}\p{N}_. ()-]/gu, "_"), NAME_LENGTH);
}

function downloadInBrowser(name: string, blob: Blob) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");

  link.href = url;
  link.download = cleanName(name);
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 3000);
}

export async function download(name: string, contents: BlobPart, mime: string) {
  const blob = new Blob([contents], { type: mime });

  if (!isTauri()) {
    downloadInBrowser(name, blob);

    return;
  }

  await command("save_download", {
    name: cleanName(name),
    data: await fileBase64(blob),
  });
}

export async function reportedSave(
  save: () => Promise<void>,
  t: T,
  notify?: (text: string) => void,
) {
  try {
    await save();
  } catch (problem) {
    notify?.(t("editFailed").replace("{error}", String(problem)));
  }
}
