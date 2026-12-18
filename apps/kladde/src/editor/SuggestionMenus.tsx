import { SuggestionMenuController } from "@blocknote/react";
import { filterSuggestionItems } from "@blocknote/core";
import { insertDay, pageSuggestions } from "./pageLinks";
import { localDay } from "./dateChip";
import { slashItems, type SlashMenuProps } from "./slashItems";

function dayItems({ editor, t }: SlashMenuProps, query: string) {
  return filterSuggestionItems(
    [
      {
        title: t("today"),
        aliases: ["today", "heute", "date", "datum"],
        onItemClick: () => insertDay(editor, localDay()),
      },
      {
        title: t("tomorrow"),
        aliases: ["tomorrow", "morgen", "date", "datum"],
        onItemClick: () => insertDay(editor, localDay(1)),
      },
    ],
    query,
  );
}

export function SuggestionMenus(props: SlashMenuProps) {
  const { editor, book, t } = props;
  const mentions = (query: string) => pageSuggestions(editor, book, t, query);

  return (
    <>
      <SuggestionMenuController
        triggerCharacter="/"
        getItems={async (query) => slashItems(props, query)}
      />
      <SuggestionMenuController
        triggerCharacter="@"
        getItems={async (query) => [
          ...mentions(query),
          ...dayItems(props, query),
        ]}
      />
      <SuggestionMenuController
        triggerCharacter="[["
        getItems={async (query) => mentions(query)}
      />
    </>
  );
}
