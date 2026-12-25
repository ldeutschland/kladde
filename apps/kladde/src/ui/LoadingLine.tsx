import { LoaderCircle } from "lucide-react";
import type { T } from "../locale/locale";

export function LoadingLine({ t }: { t: T }) {
  return (
    <p className="loadingline" role="status">
      <LoaderCircle className="spin" aria-hidden="true" />
      {t("loading")}
    </p>
  );
}
