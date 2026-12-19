import { describe, expect, it } from "vitest";
import { SYNC_OFF, statusFromError, syncDetails } from "../../src/sync/sync";
import { readableError, usesIcloud } from "../../src/sync/accountTypes";
import { translator } from "../../src/locale/locale";

const t = translator("de");

describe("iCloud sync states", () => {
  it("treats a device signed out of iCloud like a sign-in problem", () => {
    const status = statusFromError("sync:icloud_signed_out", SYNC_OFF);

    expect(status.phase).toBe("auth");
    expect(status.problem).toBe("icloud_signed_out");
    expect(syncDetails(status, t, String)[0]).toContain(
      "nicht bei iCloud angemeldet",
    );
  });

  it("explains data deleted in iCloud settings without hiding local data", () => {
    const status = statusFromError("sync:icloud_reset", SYNC_OFF);

    expect(status.phase).toBe("error");
    expect(syncDetails(status, t, String)[0]).toContain(
      "auf diesem Gerät sind noch da",
    );
  });

  it("turns account setup refusals into readable sentences", () => {
    expect(readableError("Error: sync:icloud_password", t)).toBe(
      "Passwort oder Wiederherstellungsschlüssel stimmt nicht.",
    );
    expect(readableError("sync:relay_connected", t)).toBe(
      "Trenne zuerst die Verbindung zum Kladde-Server.",
    );
  });

  it("tells iCloud accounts apart from relay accounts", () => {
    expect(usesIcloud(["", "", "s", "d", "icloud"])).toBe(true);
    expect(usesIcloud(["https://x", "u", "s", "d", "relay"])).toBe(false);
    expect(usesIcloud(null)).toBe(false);
  });
});
