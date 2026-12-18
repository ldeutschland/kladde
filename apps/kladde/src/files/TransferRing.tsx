import type { T } from "../locale/locale";
import { useTransfers } from "./useTransfers";

const FULL = 100;

export function TransferRing({ t }: { t: T }) {
  const { overview } = useTransfers();

  if (!overview.total || overview.done >= overview.total) return null;
  const share = Math.floor((overview.done / overview.total) * FULL);

  return (
    <svg
      className="transferring"
      viewBox="0 0 16 16"
      role="img"
      aria-label={t("transfersProgress").replace("{percent}", String(share))}
    >
      <circle cx="8" cy="8" r="6" pathLength={FULL} />
      <circle
        cx="8"
        cy="8"
        r="6"
        pathLength={FULL}
        strokeDasharray={share + " " + FULL}
        transform="rotate(-90 8 8)"
      />
    </svg>
  );
}
