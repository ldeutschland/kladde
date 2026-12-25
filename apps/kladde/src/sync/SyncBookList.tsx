import { CloudOff, HardDrive, LoaderCircle } from "lucide-react";
import type { T } from "../locale/locale";
import { LoadingLine } from "../ui/LoadingLine";
import { firstLetter } from "../workspace/commands";
import {
  percentOf,
  shownProgress,
  useSyncProgress,
  type SpaceProgress,
} from "./syncProgress";
import {
  choiceState,
  choiceWord,
  removable,
  syncsHere,
  type SyncBooks,
  type SyncChoice,
} from "./useSyncBooks";

interface RowProps {
  choice: SyncChoice;
  open: boolean;
  pending: boolean;
  progress: SpaceProgress | null;
  locked: boolean;
  t: T;
  toggle: (choice: SyncChoice) => void;
  remove: (choice: SyncChoice) => void;
}

function bookName(choice: SyncChoice, t: T) {
  if (choice.drive) return t("drive");
  if (choice.title === null) return t("bookOnServer");

  return choice.title || t("untitled");
}

function progressText(choice: SyncChoice, progress: SpaceProgress, t: T) {
  const arriving = choiceState(choice) === "arriving";
  const word = arriving ? "bookArrivingPercent" : "syncingPercent";

  return t(word).replace("{percent}", String(percentOf(progress)));
}

function currentState({ choice, pending, progress, t }: RowProps) {
  if (progress) return progressText(choice, progress, t);

  return pending ? t("syncing") : t(choiceWord(choice));
}

function stateText(props: RowProps) {
  const state = currentState(props);

  return props.open ? state + " · " + props.t("bookOpen") : state;
}

function RemoveButton(props: RowProps & { name: string }) {
  const { choice, name, pending, locked, t, remove } = props;

  if (!removable(choice)) return null;

  return (
    <button
      className="syncbookremove"
      aria-label={t("removeBookLabel").replace("{name}", name)}
      title={t("removeFromServer")}
      disabled={pending || locked}
      onClick={() => remove(choice)}
    >
      <CloudOff aria-hidden />
    </button>
  );
}

function BookRow(props: RowProps) {
  const { choice, pending, progress, locked, t, toggle } = props;
  const name = bookName(choice, t);

  return (
    <li className={"syncbook " + choiceState(choice)}>
      <span className="avatar">
        {choice.drive ? <HardDrive aria-hidden /> : firstLetter(name)}
      </span>
      <span className="grow syncbookname">
        <strong>{name}</strong>
        <small>{stateText(props)}</small>
      </span>
      {(pending || progress) && <LoaderCircle className="spin" aria-hidden />}
      <RemoveButton {...props} name={name} />
      <button
        className="switchitem"
        aria-pressed={syncsHere(choice)}
        aria-label={t("syncBookLabel").replace("{name}", name)}
        disabled={pending || locked}
        onClick={() => toggle(choice)}
      >
        <span className="switch" />
      </button>
    </li>
  );
}

export function SyncBookList({
  books,
  open,
  locked,
  t,
}: {
  books: SyncBooks;
  open: string;
  locked: boolean;
  t: T;
}) {
  const progress = useSyncProgress();

  return (
    <section className="syncbooks">
      <h3>{t("syncBooks")}</h3>
      <p className="muted">{t("syncBooksHint")}</p>
      {books.loading && <LoadingLine t={t} />}
      {books.choices.length > 0 && (
        <ul>
          {books.choices.map((choice) => (
            <BookRow
              key={choice.id}
              choice={choice}
              open={choice.id === open}
              pending={books.pending.has(choice.id)}
              progress={shownProgress(progress.get(choice.id))}
              locked={locked}
              t={t}
              toggle={(next) => void books.toggle(next)}
              remove={(next) => void books.remove(next)}
            />
          ))}
        </ul>
      )}
      {books.problem && (
        <p className="formerror" role="alert">
          {books.problem}
        </p>
      )}
    </section>
  );
}
