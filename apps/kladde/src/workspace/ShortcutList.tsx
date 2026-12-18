import { useState } from "react";
import type { T, Word } from "../locale/locale";
import { useAiOn } from "../ai/aiSwitch";

type Shortcut = [keys: string, label: Word];

interface ShortcutGroup {
  title: Word;
  shortcuts: Shortcut[];
  needsAi?: boolean;
}

const ALTERNATIVES = " / ";
const FILTER_LENGTH = 64;
const KEY_WORDS = new Map<string, Word>([
  ["click", "keyClick"],
  ["space", "keySpace"],
]);

const GROUPS: ShortcutGroup[] = [
  {
    title: "general",
    shortcuts: [
      ["⌘K / ⌘P", "openSearch"],
      ["⌘N", "newPage"],
      ["⌘⇧D", "openDrive"],
      ["⌘\\", "toggleSidebar"],
      ["⌘⇧L", "toggleTheme"],
      ["⌘,", "settings"],
      ["⌘?", "shortcuts"],
    ],
  },
  {
    title: "tabsAndNavigation",
    shortcuts: [
      ["⌘T", "newTab"],
      ["⌘W", "closeTab"],
      ["⌃⇥", "nextTab"],
      ["⌃⇧⇥", "previousTab"],
      ["⌘[", "back"],
      ["⌘]", "forward"],
      ["⌘ + click", "openInNewTab"],
    ],
  },
  {
    title: "search",
    shortcuts: [
      ["↑ / ↓", "hintSelect"],
      ["↵", "hintOpen"],
      ["⌘↵", "openInNewTab"],
      ["esc", "close"],
    ],
  },
  {
    title: "findInPage",
    shortcuts: [
      ["⌘F", "findBarOpen"],
      ["↵ / ⌘G", "findNext"],
      ["⇧↵ / ⇧⌘G", "findPrevious"],
      ["esc", "close"],
    ],
  },
  {
    title: "writing",
    shortcuts: [
      ["/", "insertBlock"],
      ["⌘B", "bold"],
      ["⌘I", "italic"],
      ["⌘U", "underline"],
      ["⌘⇧S", "strikethrough"],
      ["⌘E", "inlineCode"],
      ["⌘⇧H", "highlightText"],
      ["⌘K", "linkSelection"],
      ["⌘⌥1 / ⌘⌥2 / ⌘⌥3", "headingLevels"],
      ["⌘⌥0", "plainText"],
      ["⌘⇧7", "numberedList"],
      ["⌘⇧8", "bulletList"],
      ["⌘⇧9", "checkList"],
      ["⌘⇧6", "toggleList"],
      ["⇥ / ⇧⇥", "indentBlock"],
      ["⌘Z", "undo"],
      ["⌘⇧Z", "redo"],
      ["esc", "selectBlocks"],
    ],
  },
  {
    title: "selectedBlocks",
    shortcuts: [
      ["↑ / ↓", "moveSelection"],
      ["⇧↑ / ⇧↓", "extendSelection"],
      ["⌘A", "selectAll"],
      ["⌘C", "copy"],
      ["⌘X", "cut"],
      ["⌘D", "duplicate"],
      ["⌫", "delete"],
      ["↵", "continueText"],
      ["esc", "clearSelection"],
    ],
  },
  {
    title: "ai",
    needsAi: true,
    shortcuts: [
      ["⌘J", "toggleAiPanel"],
      ["⌘J", "aiInText"],
      ["space", "aiOnEmptyLine"],
      ["↵", "send"],
      ["⇧↵", "newLine"],
    ],
  },
  {
    title: "drive",
    shortcuts: [
      ["⌘F", "searchDrive"],
      ["⌘↑", "parentFolder"],
      ["space", "preview"],
      ["↵", "rename"],
      ["⌘I", "driveInfo"],
      ["⌘C", "copy"],
      ["⌘V", "paste"],
      ["⌥⌘V", "driveMoveHere"],
      ["⌘D", "duplicate"],
      ["⌘Z", "undo"],
      ["⌘⇧Z", "redo"],
      ["⌘ + click", "addToSelection"],
      ["⇧ + click", "selectRange"],
    ],
  },
  {
    title: "imagesAndPdfs",
    shortcuts: [
      ["⌘+", "zoomIn"],
      ["⌘-", "zoomOut"],
      ["⌘0", "zoomFit"],
      ["← / →", "pageThrough"],
      ["⌘F", "findInPdf"],
      ["esc", "close"],
    ],
  },
  {
    title: "quickNote",
    shortcuts: [
      ["⌘⌥⇧N", "quickNoteAnywhere"],
      ["⌘↵", "save"],
    ],
  },
];

function spelled(combo: string, t: T) {
  return combo
    .split(" ")
    .map((part) => {
      const word = KEY_WORDS.get(part);

      return word ? t(word) : part;
    })
    .join(" ");
}

function matches([keys, label]: Shortcut, query: string, t: T) {
  const text = t(label) + " " + spelled(keys, t);

  return text.toLowerCase().includes(query);
}

function shownGroups(query: string, aiOn: boolean, t: T) {
  const wanted = query.trim().toLowerCase();

  return GROUPS.filter((group) => aiOn || !group.needsAi)
    .map((group) =>
      t(group.title).toLowerCase().includes(wanted)
        ? group
        : {
            ...group,
            shortcuts: group.shortcuts.filter((shortcut) =>
              matches(shortcut, wanted, t),
            ),
          },
    )
    .filter((group) => group.shortcuts.length > 0);
}

function Keys({ keys, t }: { keys: string; t: T }) {
  return (
    <dd>
      {keys.split(ALTERNATIVES).map((combo, index) => (
        <span key={combo}>
          {index > 0 && "/"}
          <kbd>{spelled(combo, t)}</kbd>
        </span>
      ))}
    </dd>
  );
}

export function ShortcutList({ t }: { t: T }) {
  const [query, setQuery] = useState("");
  const groups = shownGroups(query, useAiOn(), t);

  return (
    <div className="shortcutlist">
      <input
        autoFocus
        type="search"
        aria-label={t("shortcutsFilter")}
        placeholder={t("shortcutsFilter")}
        maxLength={FILTER_LENGTH}
        value={query}
        onChange={(e) => setQuery(e.target.value)}
      />
      {groups.length === 0 && <p className="muted">{t("noResults")}</p>}
      <div className="shortcutgroups">
        {groups.map((group) => (
          <section key={group.title}>
            <h3>{t(group.title)}</h3>
            <dl>
              {group.shortcuts.map(([keys, label]) => (
                <div key={label}>
                  <dt>{t(label)}</dt>
                  <Keys keys={keys} t={t} />
                </div>
              ))}
            </dl>
          </section>
        ))}
      </div>
    </div>
  );
}
