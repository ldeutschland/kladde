import { X } from "lucide-react";
import type { T } from "../locale/locale";
import { reportImportProblem, useImportProblem } from "./importProgress";

export function Problem({
  problem,
  dismiss,
  t,
}: {
  problem: string;
  dismiss: () => void;
  t: T;
}) {
  if (!problem) return null;

  return (
    <div className="drivealert" role="alert">
      <p className="driveproblem">{problem}</p>
      <button aria-label={t("close")} title={t("close")} onClick={dismiss}>
        <X />
      </button>
    </div>
  );
}

export function ImportProblem({ t }: { t: T }) {
  const problem = useImportProblem();

  return (
    <Problem problem={problem} dismiss={() => reportImportProblem("")} t={t} />
  );
}
