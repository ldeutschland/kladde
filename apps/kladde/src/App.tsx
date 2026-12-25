import { Suspense, useCallback, useEffect, useState } from "react";
import { useAppShortcutsBeforeSetup } from "./appShortcuts/useAppShortcuts";
import { Notebook } from "./notebook/notebook";
import { command } from "./platform/native";
import { ErrorBoundary } from "./ui/ErrorBoundary";
import { deviceLanguage, translator, type T } from "./locale/locale";
import { Panel } from "./ui/dialog";
import { ContextMenuHost } from "./ui/ContextMenu";
import { Workspace } from "./workspace/Workspace";
import { SnapshotsPanel, useHasSnapshots } from "./files/SnapshotPanel";
import { icloudStatus } from "./sync/useIcloud";
import { preferDestination, type Destination } from "./sync/destination";
import appIcon from "../icon.svg";

async function startingBook(list: [string, string][]) {
  const opened = await command<string | null>("opened_space");
  const known = list.some(([id]) => id === opened);

  return known ? opened : list[0]?.[0];
}

function Loading({ label }: { label: string }) {
  return (
    <main className="welcome" aria-busy="true">
      <span className="spinner" role="status" aria-label={label} />
    </main>
  );
}

function useIcloudOffered() {
  const [offered, setOffered] = useState(false);

  useEffect(() => {
    void icloudStatus(false).then((state) => setOffered(state.offered));
  }, []);

  return offered;
}

function StartScreen({
  ready,
  t,
  start,
  recover,
}: {
  ready: boolean;
  t: T;
  start: (sync: boolean) => void;
  recover: () => void;
}) {
  const recoverable = useHasSnapshots();
  const icloud = useIcloudOffered();
  const startSyncing = (destination: Destination) => {
    preferDestination(destination);
    start(true);
  };

  useAppShortcutsBeforeSetup(ready);
  if (!ready) return <Loading label={t("loading")} />;

  return (
    <main className="welcome">
      <div>
        <img className="appmark" src={appIcon} alt="" />
        <h1>{t("welcome")}</h1>
        <p>{t("intro")}</p>
        <div className="welcomeactions">
          <button className="primary" onClick={() => start(false)}>
            {t("local")}
          </button>
          {icloud && (
            <button onClick={() => startSyncing("icloud")}>
              {t("syncWithIcloud")}
            </button>
          )}
          <button onClick={() => startSyncing("server")}>
            {t("ownServer")}
          </button>
          {recoverable && (
            <button onClick={recover}>{t("snapshotRecover")}</button>
          )}
        </div>
      </div>
    </main>
  );
}

type BookList = [string, string][];
type Setter<Value> = (value: Value) => void;

function useStartup(
  refresh: () => Promise<void>,
  setPlatform: Setter<string>,
  setError: Setter<string>,
) {
  useEffect(() => {
    void command<string>("platform")
      .then(setPlatform)
      .catch((error) => setError(String(error)));
    void refresh().catch((error) => setError(String(error)));

    const report = (event: PromiseRejectionEvent) => {
      event.preventDefault();
      setError(String(event.reason));
    };

    window.addEventListener("unhandledrejection", report);

    return () => window.removeEventListener("unhandledrejection", report);
  }, [refresh]);
}

function useAppSession() {
  const [platform, setPlatform] = useState("macos");
  const [books, setBooks] = useState<BookList>([]);
  const [book, setBook] = useState<Notebook | null>(null);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState("");
  const [account, setAccount] = useState(false);
  const [notice, setNotice] = useState("");
  const refresh = useCallback(async (id?: string, message = "") => {
    setReady(false);
    setNotice(message);
    const list = await command<BookList>("spaces");

    setBooks(list);
    const target = id ?? (await startingBook(list));

    if (target) setBook(await Notebook.open(target));
    if (id) await command("remember_space", { id });
    setReady(true);
  }, []);
  const reloadBooks = useCallback(async () => {
    setBooks(await command<BookList>("spaces"));
  }, []);

  useStartup(refresh, setPlatform, setError);

  async function start(sync: boolean, title: string) {
    const created = await Notebook.create(title);

    setBooks(await command("spaces"));
    setBook(created);
    setAccount(sync);
  }

  return {
    platform,
    books,
    book,
    ready,
    error,
    setError,
    account,
    notice,
    refresh,
    reloadBooks,
    start,
  };
}

type Session = ReturnType<typeof useAppSession>;

function FailedWorkspace({ t, recover }: { t: T; recover: () => void }) {
  return (
    <main className="welcome">
      <div className="emptystate">
        <p>{t("appFailed")}</p>
        <button className="primary" onClick={() => location.reload()}>
          {t("retry")}
        </button>
        <button onClick={recover}>{t("snapshotRecover")}</button>
      </div>
    </main>
  );
}

function OpenWorkspace({
  book,
  session,
  t,
  recover,
}: {
  book: Notebook;
  session: Session;
  t: T;
  recover: () => void;
}) {
  return (
    <ErrorBoundary
      key={book.id}
      fallback={<FailedWorkspace t={t} recover={recover} />}
    >
      <Suspense fallback={<Loading label={t("loading")} />}>
        <Workspace
          key={book.id}
          book={book}
          mobile={session.platform === "ios"}
          books={session.books}
          changeBook={session.refresh}
          reloadBooks={session.reloadBooks}
          initialSync={session.account}
          initialNotice={session.notice}
        />
      </Suspense>
    </ErrorBoundary>
  );
}

function ErrorPanel({
  session,
  t,
  recover,
}: {
  session: Session;
  t: T;
  recover: () => void;
}) {
  const retry = async () => {
    session.setError("");
    await session.book?.flush();
    if (!session.book || !session.ready) await session.refresh();
  };

  return (
    <Panel t={t} title={t("err")} close={() => session.setError("")}>
      <p role="alert">{session.error}</p>
      <footer>
        {!session.book && (
          <button
            onClick={() => {
              session.setError("");
              recover();
            }}
          >
            {t("snapshotRecover")}
          </button>
        )}
        <button className="primary" onClick={() => void retry()}>
          {t("retry")}
        </button>
      </footer>
    </Panel>
  );
}

export function App() {
  const session = useAppSession();
  const [recovering, setRecovering] = useState(false);
  const { book } = session;
  const lang = deviceLanguage();
  const t = translator(lang);
  const recover = () => setRecovering(true);

  return (
    <>
      {book ? (
        <OpenWorkspace book={book} session={session} t={t} recover={recover} />
      ) : (
        <StartScreen
          ready={session.ready}
          t={t}
          start={(sync) => void session.start(sync, t("firstBook"))}
          recover={recover}
        />
      )}
      {!book && <ContextMenuHost t={t} />}
      {session.error && (
        <ErrorPanel session={session} t={t} recover={recover} />
      )}
      {recovering && (
        <SnapshotsPanel t={t} lang={lang} close={() => setRecovering(false)} />
      )}
    </>
  );
}
