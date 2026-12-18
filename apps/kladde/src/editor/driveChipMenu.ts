import type { MouseEvent } from "react";
import { CopyPlus, HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { linkedPage } from "../notebook/links";
import { requestDriveItem } from "../drive/driveSteps";
import { showContextMenu } from "../ui/ContextMenu";
import {
  copyProblemWord,
  insertDriveCopies,
  type CopyTarget,
} from "./driveDrops";
import { BLOCK_SELECTOR } from "./selectionDom";

interface ChipMenuOptions extends CopyTarget {
  t: T;
  notify: (text: string) => void;
}

function chipAt(target: EventTarget) {
  const chip = (target as Element).closest?.(".pagelink[data-kind='file']");
  const id = chip && linkedPage(chip.getAttribute("href") ?? "");
  const block = chip?.closest(BLOCK_SELECTOR)?.getAttribute("data-id");

  return id && block ? { id, block } : null;
}

export function driveChipMenu(
  event: MouseEvent<HTMLElement>,
  options: ChipMenuOptions,
) {
  const chip = chipAt(event.target);

  if (!chip) return;
  event.stopPropagation();
  const { t, notify } = options;
  const copy = () =>
    insertDriveCopies(options, [chip.id], chip.block, "after").catch((error) =>
      notify(t(copyProblemWord(error))),
    );

  showContextMenu(event, [
    {
      label: t("driveShowInDrive"),
      icon: HardDrive,
      run: () => requestDriveItem(chip.id),
    },
    { label: t("driveInsertCopy"), icon: CopyPlus, run: () => void copy() },
  ]);
}
