import { LogOut, Trash2 } from "lucide-react";
import { useState } from "react";
import type { T } from "../locale/locale";
import { LoadingLine } from "../ui/LoadingLine";
import {
  usesIcloud,
  type SyncAction,
  type SyncPanelProps,
} from "./accountTypes";
import { useSyncAccount, type SyncAccount } from "./useSyncAccount";
import { useAccountManagement } from "./useAccountManagement";
import { useAccountForm } from "./useAccountForm";
import { useSyncBooks } from "./useSyncBooks";
import { useIcloud, type Icloud } from "./useIcloud";
import { takeDestination, type Destination } from "./destination";
import { AccountOverview } from "./AccountOverview";
import { AccountForm } from "./AccountForm";
import { IcloudForm, IcloudKeyForm } from "./IcloudForm";
import { SignOutPanel } from "./SignOutPanel";
import type { SyncProblem } from "./sync";

const START_ACTIONS = ["login", "register"] as const;

function icloudKeyAction(action: SyncAction, problem: SyncProblem | null) {
  if (action === "renew")
    return problem === "icloud_signed_out" ? null : "join";

  return action === "change" || action === "revoke" ? action : null;
}

function NoAccount({ t, account }: { t: T; account: SyncAccount }) {
  return (
    <>
      <p className="muted">{t("noAccount")}</p>
      {account.action !== "recover" && (
        <div className="segmented wide" role="radiogroup">
          {START_ACTIONS.map((key) => (
            <button
              key={key}
              type="button"
              role="radio"
              aria-checked={account.action === key}
              onClick={() => account.chooseAction(key)}
            >
              {t(key)}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

function DestinationChoice({
  t,
  destination,
  choose,
}: {
  t: T;
  destination: Destination;
  choose: (next: Destination) => void;
}) {
  const options: [Destination, "icloud" | "ownServer"][] = [
    ["icloud", "icloud"],
    ["server", "ownServer"],
  ];

  return (
    <div
      className="segmented wide"
      role="radiogroup"
      aria-label={t("syncDestination")}
    >
      {options.map(([key, word]) => (
        <button
          key={key}
          type="button"
          role="radio"
          aria-checked={destination === key}
          onClick={() => choose(key)}
        >
          {t(word)}
        </button>
      ))}
    </div>
  );
}

function SignedOut(props: {
  t: T;
  account: SyncAccount;
  icloud: Icloud;
  connect: () => Promise<void>;
}) {
  const { t, account, icloud } = props;
  const [destination, setDestination] = useState<Destination>(
    () => takeDestination() ?? "icloud",
  );
  const offered = icloud.state?.offered ?? false;
  const shown = offered ? destination : "server";

  function choose(next: Destination) {
    setDestination(next);
    account.fail("");
    account.setPhrase(null);
  }

  return (
    <>
      {offered && (
        <DestinationChoice t={t} destination={shown} choose={choose} />
      )}
      {shown === "icloud" ? (
        <IcloudForm t={t} account={account} icloud={icloud} />
      ) : (
        <>
          <NoAccount t={t} account={account} />
          <AccountForm t={t} account={account} connect={props.connect} />
        </>
      )}
    </>
  );
}

export function SyncPanel(props: SyncPanelProps) {
  const { t } = props;
  const account = useSyncAccount(props);
  const management = useAccountManagement(props, account);
  const books = useSyncBooks(props, account);
  const icloud = useIcloud(props, account, management);
  const { connect } = useAccountForm(props, account, management);
  const { info, busy, error } = account;
  const relay = info && !usesIcloud(info);
  const showForm = relay && account.action !== "login";
  const keyAction =
    info && usesIcloud(info)
      ? icloudKeyAction(account.action, props.status.problem)
      : null;

  if (account.loading) return <LoadingLine t={t} />;

  return (
    <div className="syncpanel">
      {info ? (
        <AccountOverview
          panel={props}
          info={info}
          account={account}
          management={management}
          books={books}
        />
      ) : (
        <SignedOut t={t} account={account} icloud={icloud} connect={connect} />
      )}
      {showForm && <AccountForm t={t} account={account} connect={connect} />}
      {keyAction && (
        <IcloudKeyForm
          t={t}
          account={account}
          icloud={icloud}
          action={keyAction}
        />
      )}
      {info && !showForm && !keyAction && error && (
        <p className="formerror" role="alert">
          {error}
        </p>
      )}
      {info !== null && (
        <button
          className="outline"
          disabled={busy}
          onClick={management.signOut}
        >
          <LogOut />
          {t("signOut")}
        </button>
      )}
      {info && (
        <button
          className="dangerlink"
          disabled={busy}
          onClick={() => void management.eraseAccount()}
        >
          <Trash2 />
          {t(usesIcloud(info) ? "eraseIcloud" : "eraseAccount")}
        </button>
      )}
      {info !== null && management.signingOut && (
        <SignOutPanel
          t={t}
          icloud={usesIcloud(info)}
          close={management.stayIn}
        />
      )}
    </div>
  );
}
