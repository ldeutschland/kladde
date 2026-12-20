import { useEffect, useState } from "react";
import { LoaderCircle } from "lucide-react";
import type { T, Word } from "../locale/locale";
import { Panel } from "../ui/dialog";
import { readableError } from "./accountTypes";
import {
  accountLeaving,
  removedBy,
  signOut,
  unsentIn,
  unsentLine,
  type AccountSpace,
  type Keep,
  type Leaving,
} from "./signOut";

const REFRESH_MS = 2000;
const KEEPS: [Keep, Word][] = [
  ["notebooks", "signOutKeepNotebooks"],
  ["nothing", "signOutKeepNothing"],
];

interface Check {
  leaving: Leaving | null;
  failed: string;
}

function useLeaving(t: T) {
  const [check, setCheck] = useState<Check>({ leaving: null, failed: "" });

  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;

    async function refresh() {
      const next = await accountLeaving().then(
        (leaving): Check => ({ leaving, failed: leaving ? "" : t("err") }),
        (problem): Check => ({
          leaving: null,
          failed: readableError(problem, t),
        }),
      );

      if (!live) return;
      setCheck(next);
      timer = setTimeout(() => void refresh(), REFRESH_MS);
    }

    void refresh();

    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, []);

  return check;
}

function KeepChoice(props: { t: T; keep: Keep; choose: (keep: Keep) => void }) {
  const { t, keep, choose } = props;

  return (
    <div
      className="segmented wide"
      role="radiogroup"
      aria-label={t("signOutKeep")}
    >
      {KEEPS.map(([key, word]) => (
        <button
          key={key}
          type="button"
          role="radio"
          aria-checked={keep === key}
          onClick={() => choose(key)}
        >
          {t(word)}
        </button>
      ))}
    </div>
  );
}

function keepHint(keep: Keep, leaving: Leaving | null): Word {
  if (keep === "notebooks") return "signOutNotebooksHint";

  return leaving?.others === 0 ? "signOutNothingFresh" : "signOutNothingHint";
}

function UnsentNote({ t, spaces }: { t: T; spaces: AccountSpace[] }) {
  return (
    <div className="signoutunsent" aria-live="polite">
      <p>{t("signOutUnsent")}</p>
      <ul>
        {spaces.map((space) => (
          <li key={space.id}>{unsentLine(space, t)}</li>
        ))}
      </ul>
      <p>{t("signOutUnsentHint")}</p>
    </div>
  );
}

export function SignOutPanel(props: {
  t: T;
  icloud: boolean;
  close: () => void;
}) {
  const { t, icloud, close } = props;
  const [keep, setKeep] = useState<Keep>("notebooks");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const check = useLeaving(t);
  const unsent = check.leaving ? unsentIn(removedBy(check.leaving, keep)) : [];
  const risky = unsent.length > 0 || Boolean(check.failed);
  const waiting = !check.leaving && !check.failed;

  async function confirm() {
    setBusy(true);
    setProblem("");

    try {
      await signOut(keep);
    } catch (error) {
      setProblem(readableError(error, t));
      setBusy(false);
    }
  }

  return (
    <Panel
      title={t("signOutQuestion")}
      t={t}
      close={close}
      className="ask signout"
    >
      <p className="askdetail">
        {t(icloud ? "signOutIcloudDetail" : "signOutDetail")}
      </p>
      <KeepChoice t={t} keep={keep} choose={setKeep} />
      <p className="settinghint">{t(keepHint(keep, check.leaving))}</p>
      {unsent.length > 0 && <UnsentNote t={t} spaces={unsent} />}
      {(problem || check.failed) && (
        <p className="formerror" role="alert">
          {problem || check.failed}
        </p>
      )}
      <footer>
        <button type="button" onClick={close}>
          {t("cancel")}
        </button>
        <button
          type="button"
          className={risky ? "dangerbutton" : "primary"}
          disabled={busy || waiting}
          onClick={() => void confirm()}
        >
          {(busy || waiting) && <LoaderCircle className="spin" />}
          {t(waiting ? "signOutChecking" : "signOut")}
        </button>
      </footer>
    </Panel>
  );
}
