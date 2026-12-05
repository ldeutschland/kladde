import { useState } from "react";
import { HardDrive } from "lucide-react";
import type { T } from "../locale/locale";
import { switchDrive, switchProblem } from "./driveSwitch";

export function DriveOff({ t }: { t: T }) {
  const [problem, setProblem] = useState("");

  return (
    <article className="driveview">
      <div className="driveempty">
        <HardDrive />
        <p>{t("driveOffHere")}</p>
        <small>{t("driveOffHint")}</small>
        <button
          className="primary"
          onClick={() =>
            switchDrive(true).catch((error) =>
              setProblem(switchProblem(error, t)),
            )
          }
        >
          {t("driveTurnOn")}
        </button>
        {problem && (
          <p className="driveproblem" role="alert">
            {problem}
          </p>
        )}
      </div>
    </article>
  );
}
