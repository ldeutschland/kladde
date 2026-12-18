import { useState } from "react";
import { ArrowDown, ArrowUp, Check, ChevronDown } from "lucide-react";
import type { T, Word } from "../locale/locale";
import { Popover } from "../ui/dialog";
import {
  GROUP_KEYS,
  SORT_KEYS,
  type GroupKey,
  type SortKey,
  type ViewSettings,
} from "./driveLayout";

const POPOVER_WIDTH = 240;

export const SORT_WORDS: Record<SortKey, Word> = {
  name: "name",
  kind: "driveKind",
  modified: "driveModified",
  size: "driveSize",
};

const ORDER_WORDS: Record<SortKey, [Word, Word]> = {
  name: ["driveAToZ", "driveZToA"],
  kind: ["driveAToZ", "driveZToA"],
  modified: ["driveOldestFirst", "driveNewestFirst"],
  size: ["driveSmallestFirst", "driveLargestFirst"],
};

const GROUP_WORDS: Record<GroupKey, Word> = {
  none: "driveGroupNone",
  kind: "driveKind",
  date: "driveGroupDate",
};

interface Choice<V> {
  value: V;
  label: string;
}

function Choices<V extends string | boolean>({
  label,
  choices,
  chosen,
  choose,
}: {
  label: string;
  choices: Choice<V>[];
  chosen: V;
  choose: (value: V) => void;
}) {
  return (
    <div className="drivearrangegroup" role="radiogroup" aria-label={label}>
      <h3>{label}</h3>
      {choices.map((choice) => (
        <button
          key={String(choice.value)}
          role="radio"
          aria-checked={choice.value === chosen}
          onClick={() => choose(choice.value)}
        >
          <Check aria-hidden="true" />
          {choice.label}
        </button>
      ))}
    </div>
  );
}

function orderChoices(sort: SortKey, t: T): Choice<boolean>[] {
  const [ascending, descending] = ORDER_WORDS[sort];

  return [
    { value: false, label: t(ascending) },
    { value: true, label: t(descending) },
  ];
}

function ArrangePanel({
  view,
  changeView,
  t,
}: {
  view: ViewSettings;
  changeView: (next: Partial<ViewSettings>) => void;
  t: T;
}) {
  return (
    <div className="drivearrange">
      <Choices
        label={t("driveSortBy")}
        choices={SORT_KEYS.map((key) => ({
          value: key,
          label: t(SORT_WORDS[key]),
        }))}
        chosen={view.sort}
        choose={(sort) => changeView({ sort })}
      />
      <Choices
        label={t("driveOrder")}
        choices={orderChoices(view.sort, t)}
        chosen={view.descending}
        choose={(descending) => changeView({ descending })}
      />
      <Choices
        label={t("driveGroupBy")}
        choices={GROUP_KEYS.map((key) => ({
          value: key,
          label: t(GROUP_WORDS[key]),
        }))}
        chosen={view.group}
        choose={(group) => changeView({ group })}
      />
    </div>
  );
}

function arrangedText(view: ViewSettings, t: T) {
  const sorted = t(SORT_WORDS[view.sort]);

  return view.group === "none"
    ? sorted
    : sorted + " · " + t(GROUP_WORDS[view.group]);
}

export function ArrangeButton({
  view,
  changeView,
  t,
}: {
  view: ViewSettings;
  changeView: (next: Partial<ViewSettings>) => void;
  t: T;
}) {
  const [anchor, setAnchor] = useState<DOMRect | null>(null);
  const Arrow = view.descending ? ArrowDown : ArrowUp;
  const direction = t(view.descending ? "descending" : "ascending");
  const text = arrangedText(view, t);

  return (
    <>
      <button
        className="drivearrangebutton"
        aria-haspopup="dialog"
        aria-label={t("driveArrange") + ": " + text + ", " + direction}
        title={t("driveArrange")}
        onClick={(e) => setAnchor(e.currentTarget.getBoundingClientRect())}
      >
        <Arrow aria-hidden="true" />
        <span>{text}</span>
        <ChevronDown aria-hidden="true" />
      </button>
      {anchor && (
        <Popover
          anchor={anchor}
          label={t("driveArrange")}
          close={() => setAnchor(null)}
          width={POPOVER_WIDTH}
        >
          <ArrangePanel view={view} changeView={changeView} t={t} />
        </Popover>
      )}
    </>
  );
}
