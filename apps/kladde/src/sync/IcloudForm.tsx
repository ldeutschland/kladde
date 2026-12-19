import { Cloud, LoaderCircle } from "lucide-react";
import type { T, Word } from "../locale/locale";
import { PhraseCheck } from "./AccountForm";
import type { SyncAccount } from "./useSyncAccount";
import type { Icloud, IcloudAccount, IcloudAction } from "./useIcloud";

const MIN_PASSWORD = 12;
const MAX_PASSWORD = 1024;

const ACCOUNT_TEXT: Record<Exclude<IcloudAccount, "available">, Word> = {
  none: "icloudSignedOut",
  restricted: "icloudRestricted",
  unavailable: "icloudUnavailableNow",
  unknown: "icloudUnavailableNow",
};

const ACTION_TEXT: Record<IcloudAction, Word> = {
  create: "icloudSetUp",
  join: "icloudJoin",
  recover: "icloudRecover",
};

interface FormProps {
  t: T;
  account: SyncAccount;
  icloud: Icloud;
}

function SecretFields({ t, action }: { t: T; action: IcloudAction }) {
  if (action === "recover") {
    return (
      <label>
        {t("recovery")}
        <input name="recovery" type="password" required autoComplete="off" />
      </label>
    );
  }

  return (
    <label>
      {t("password")}
      <input
        name="password"
        type="password"
        required
        minLength={MIN_PASSWORD}
        maxLength={MAX_PASSWORD}
        autoComplete={action === "create" ? "new-password" : "current-password"}
      />
    </label>
  );
}

function Hint({ t, action }: { t: T; action: IcloudAction }) {
  return (
    <p className="hint">
      {t(action === "create" ? "icloudPasswordHint" : "icloudExistingHint")}
    </p>
  );
}

function Footer({ t, account, icloud }: FormProps) {
  const { action, choose } = icloud;

  return (
    <footer>
      {action === "join" && (
        <button
          type="button"
          className="link"
          onClick={() => choose("recover")}
        >
          {t("forgotPassword")}
        </button>
      )}
      {action === "recover" && (
        <button type="button" className="link" onClick={() => choose("join")}>
          {t("backToLogin")}
        </button>
      )}
      <button className="primary" disabled={account.busy}>
        {account.busy && <LoaderCircle className="spin" />}
        {account.busy ? t("syncing") : t(ACTION_TEXT[action])}
      </button>
    </footer>
  );
}

function Unavailable({ t, icloud }: { t: T; icloud: Icloud }) {
  const state = icloud.state;

  if (!state) return <p className="muted">{t("icloudChecking")}</p>;
  if (state.account === "available") return null;

  return (
    <div className="stacked">
      <p className="muted">{t(ACCOUNT_TEXT[state.account])}</p>
      <button
        type="button"
        className="outline"
        onClick={() => void icloud.refresh()}
      >
        {t("retry")}
      </button>
    </div>
  );
}

export function IcloudForm(props: FormProps) {
  const { t, account, icloud } = props;
  const ready = icloud.state?.account === "available";

  return (
    <>
      <p className="muted icloudintro">
        <Cloud />
        {t("icloudIntro")}
      </p>
      <Unavailable t={t} icloud={icloud} />
      {ready && (
        <form
          ref={account.form}
          className="stacked"
          onSubmit={(event) => {
            event.preventDefault();
            void icloud.connect();
          }}
        >
          <SecretFields t={t} action={icloud.action} />
          <Hint t={t} action={icloud.action} />
          {account.phrase && <PhraseCheck t={t} phrase={account.phrase} />}
          {account.error && (
            <p className="formerror" role="alert">
              {account.error}
            </p>
          )}
          <Footer {...props} />
        </form>
      )}
    </>
  );
}
