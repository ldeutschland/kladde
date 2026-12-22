import { useEffect, useMemo } from "react";
import { useCreateBlockNote } from "@blocknote/react";
import { CollaborationExtension } from "@blocknote/core/yjs";
import { de, en } from "@blocknote/core/locales";
import type { BlockNoteEditor } from "@blocknote/core";
import { syntaxHighlighter } from "@blocknote/code-block";
import type { Entry, Notebook } from "../notebook/notebook";
import type { T } from "../locale/locale";
import { localFile, saveFile, streamedFile } from "../files/attachments";
import { isValidLink } from "../notebook/links";
import { keepFileUrl } from "./keptBlocks";
import { schema } from "./schema";
import { usePageLinkMigration } from "./usePageLinkMigration";

const CURSOR_COLOR = "#9065b0";

interface EditorOptions {
  book: Notebook;
  entry: Entry;
  lang: string;
  t: T;
  aiEnabled: boolean;
  excluded: boolean;
  notify: (text: string) => void;
}

function clickedLink(event: MouseEvent) {
  const anchor = (event.target as Element | null)?.closest("a");

  return isValidLink(anchor?.getAttribute("href") ?? "");
}

function editorDictionary(lang: string, t: T, aiReady: boolean) {
  const words = lang === "en" ? en : de;

  if (!aiReady) return words;

  return {
    ...words,
    placeholders: { ...words.placeholders, default: t("placeholderAi") },
  };
}

export function useNotebookEditor(options: EditorOptions) {
  const { book, entry, lang, t, aiEnabled, excluded, notify } = options;
  const rebuildsWith = [entry, lang, aiEnabled, excluded];
  const files = useMemo(() => new Map<string, string>(), rebuildsWith);
  const created = useCreateBlockNote(
    {
      schema,
      dictionary: editorDictionary(lang, t, aiEnabled && !excluded),
      extensions: [
        syntaxHighlighter,
        CollaborationExtension({
          fragment: entry.doc.getXmlFragment("blocks"),
          user: { name: "", color: CURSOR_COLOR },
        }),
      ],
      links: { isValidLink, onClick: clickedLink },
      uploadFile: async (file: File, blockId?: string) => {
        try {
          const url = await saveFile(book, entry, file);

          if (blockId) setTimeout(() => keepFileUrl(entry, blockId, url));

          return url;
        } catch (problem) {
          const block = blockId && editor.getBlock(blockId);

          if (block && !(block.props as { url?: string }).url)
            editor.removeBlocks([block]);
          notify(t("uploadFailed"));
          throw problem;
        }
      },
      resolveFileUrl: async (url: string) => {
        const cached = files.get(url);

        if (cached) return cached;
        const local =
          streamedFile(book, entry, url) || (await localFile(book, entry, url));

        if (local) files.set(url, local);

        return local;
      },
    },
    rebuildsWith,
  );
  const editor = created as unknown as BlockNoteEditor;

  usePageLinkMigration(editor);

  return { editor, files };
}

export function useRegisteredEditor(
  editor: BlockNoteEditor,
  files: Map<string, string>,
  register: (editor: BlockNoteEditor | null) => void,
) {
  useEffect(() => {
    register(editor);

    return () => {
      register(null);
      for (const url of files.values()) URL.revokeObjectURL(url);
    };
  }, [editor, files, register]);
}

export function storePlainText(editor: BlockNoteEditor, entry: Entry) {
  const text = editor.blocksToMarkdownLossy();
  const meta = entry.doc.getMap("meta");

  if (meta.get("text") !== text) meta.set("text", text);
}
