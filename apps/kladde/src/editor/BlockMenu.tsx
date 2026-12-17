import {
  BlockColorsItem,
  DragHandleMenu,
  RemoveBlockItem,
  SideMenu,
  SideMenuController,
  TableColumnHeaderItem,
  TableRowHeaderItem,
  useBlockNoteEditor,
  useComponentsContext,
  useDictionary,
  useExtensionState,
  type SideMenuProps,
} from "@blocknote/react";
import { SideMenuExtension } from "@blocknote/core/extensions";
import { copyPageLink } from "../drive/driveLinkCopy";
import { pageLinkContextOf } from "./pageLinkSpec";

function CopyLinkItem() {
  const Components = useComponentsContext()!;
  const editor = useBlockNoteEditor();
  const context = pageLinkContextOf(editor);
  const block = useExtensionState(SideMenuExtension, {
    editor,
    selector: (state) => state?.block.id,
  });
  const page = context?.current && context.book.pages.get(context.current);

  if (!context || !page || !block) return null;
  const { t, notify } = context;
  const copy = () =>
    copyPageLink(page.id, block, page.title || t("untitled"))
      .then(() => notify?.(t("driveLinkCopied")))
      .catch(() => notify?.(t("linkCopyFailed")));

  return (
    <Components.Generic.Menu.Item
      className="bn-menu-item"
      onClick={() => void copy()}
    >
      {t("copyBlockLink")}
    </Components.Generic.Menu.Item>
  );
}

function BlockMenu() {
  const { drag_handle: words } = useDictionary();

  return (
    <DragHandleMenu>
      <RemoveBlockItem>{words.delete_menuitem}</RemoveBlockItem>
      <BlockColorsItem>{words.colors_menuitem}</BlockColorsItem>
      <TableRowHeaderItem>{words.header_row_menuitem}</TableRowHeaderItem>
      <TableColumnHeaderItem>
        {words.header_column_menuitem}
      </TableColumnHeaderItem>
      <CopyLinkItem />
    </DragHandleMenu>
  );
}

function MenuHandle(props: SideMenuProps) {
  return <SideMenu {...props} dragHandleMenu={BlockMenu} />;
}

export function BlockSideMenu() {
  return <SideMenuController sideMenu={MenuHandle} />;
}
