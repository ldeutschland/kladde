import { useEffect, useState } from "react";
import { loadPolicy, savePolicy, type Policy } from "../ai/assistant";
import type { T } from "../locale/locale";
import type { Notebook } from "../notebook/notebook";
import {
  semanticLabel,
  setSemantic,
  useSemanticStatus,
  type SemanticStatus,
} from "../search/semantic";
import type { Ask } from "../ui/dialog";
import { LoadingLine } from "../ui/LoadingLine";
import { SwitchItem } from "../ui/SwitchItem";

async function changed(
  drive: Notebook,
  status: SemanticStatus,
  ask: Ask,
  t: T,
) {
  if (!status.enabled) return setSemantic(drive.id, true);
  const agreed =
    status.passages === 0 ||
    (await ask(t("semanticOffAsk"), undefined, {
      detail: t("semanticOffDetail"),
      action: t("semanticTurnOff"),
    }));

  if (agreed) await setSemantic(drive.id, false);
}

function MeaningPart({ drive, ask, t }: { drive: Notebook; ask: Ask; t: T }) {
  const { status, loading, refresh } = useSemanticStatus(drive.id);
  const [failed, setFailed] = useState(false);

  if (loading) return <LoadingLine t={t} />;
  if (!status?.supported) return null;
  const toggle = () =>
    changed(drive, status, ask, t).then(
      async () => {
        setFailed(false);
        await refresh();
      },
      () => setFailed(true),
    );

  return (
    <>
      <SwitchItem
        label={t("driveSemantic")}
        pressed={status.enabled}
        toggle={() => void toggle()}
      />
      {status.enabled && (
        <p className="settinghint" role="status">
          {semanticLabel(status, t)}
        </p>
      )}
      <p className="settinghint">
        {t(status.installed ? "driveSemanticHint" : "driveSemanticModel")}
      </p>
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}

function AiPart({ drive, t }: { drive: Notebook; t: T }) {
  const [policy, setPolicy] = useState<Policy | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;

    loadPolicy(drive.id).then((loaded) => live && setPolicy(loaded));

    return () => {
      live = false;
    };
  }, [drive.id]);

  if (!policy) return <LoadingLine t={t} />;

  const toggle = () => {
    const next = { ...policy, enabled: !policy.enabled };

    savePolicy(drive.id, next).then(
      () => {
        setFailed(false);
        setPolicy(next);
      },
      () => setFailed(true),
    );
  };

  return (
    <>
      <SwitchItem
        label={t("driveAiAllowed")}
        pressed={policy.enabled}
        toggle={toggle}
      />
      <p className="settinghint">{t("driveAiHint")}</p>
      {failed && <p role="alert">{t("driveSettingFailed")}</p>}
    </>
  );
}

export function DriveSearchSettings({
  drive,
  ask,
  t,
}: {
  drive: Notebook;
  ask: Ask;
  t: T;
}) {
  return (
    <>
      <h3>{t("driveSearchAndAi")}</h3>
      <MeaningPart drive={drive} ask={ask} t={t} />
      <AiPart drive={drive} t={t} />
    </>
  );
}
