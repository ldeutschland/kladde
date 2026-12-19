import { test, expect, type Page } from "@playwright/test";

const PASSWORD = "ein langer satz als passwort";

async function startWith(page: Page, icloud: object) {
  await page.addInitScript((state) => {
    if (!sessionStorage.getItem("kladde-test-icloud-seeded")) {
      localStorage.setItem("kladde-test-icloud", JSON.stringify(state));
      sessionStorage.setItem("kladde-test-icloud-seeded", "1");
    }
  }, icloud);
  await page.goto("/");
}

async function openIcloudFromStart(page: Page) {
  await page
    .getByRole("button", { name: "Mit iCloud synchronisieren" })
    .click();
  await expect(page.getByRole("radio", { name: "iCloud" })).toBeChecked();
}

test("sets up iCloud sync from the start screen with a confirmed recovery key", async ({
  page,
}) => {
  await startWith(page, { offered: true, account: "available", exists: false });
  await openIcloudFromStart(page);
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "iCloud-Sync einrichten" }).click();
  await expect(page.locator(".phrase")).toContainText("wort1 wort2");
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.getByLabel("Wort 3").fill("wort3");
  await page.getByLabel("Wort 16").fill("wort16");
  await page.getByRole("button", { name: "iCloud-Sync einrichten" }).click();
  await expect(page.locator(".accountcard")).toContainText("iCloud");
  await expect(page.getByRole("button", { name: "Neu anmelden" })).toHaveCount(
    0,
  );
  await expect(
    page.getByRole("button", { name: "Kladde-Daten in iCloud löschen" }),
  ).toBeVisible();
});

test("refuses a wrong Kladde password for existing iCloud data", async ({
  page,
}) => {
  await startWith(page, { offered: true, account: "available", exists: true });
  await openIcloudFromStart(page);
  await expect(
    page.getByText("In deinem iCloud liegen schon Kladde-Daten"),
  ).toBeVisible();
  await page.getByLabel("Passwort", { exact: true }).fill("falsches-passwort");
  await page.getByRole("button", { name: "Mit iCloud verbinden" }).click();
  await expect(page.getByRole("alert")).toHaveText(
    "Passwort oder Wiederherstellungsschlüssel stimmt nicht.",
  );
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Mit iCloud verbinden" }).click();
  await expect(page.locator(".accountcard")).toContainText("iCloud");
});

test("asks to sign in to iCloud first and keeps the own server option", async ({
  page,
}) => {
  await startWith(page, { offered: true, account: "none", exists: null });
  await openIcloudFromStart(page);
  await expect(
    page.getByText("Melde dich in den Systemeinstellungen bei iCloud an"),
  ).toBeVisible();
  await page.getByRole("radio", { name: "Eigener Kladde-Server" }).click();
  await expect(page.getByLabel("Server")).toBeVisible();
});

test("hides iCloud where the build does not offer it", async ({ page }) => {
  await startWith(page, { offered: false, account: "unknown", exists: null });
  await expect(
    page.getByRole("button", { name: "Lokal starten" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: "Mit iCloud synchronisieren" }),
  ).toHaveCount(0);
  await page.getByRole("button", { name: "Eigener Kladde-Server" }).click();
  await expect(page.getByLabel("Server")).toBeVisible();
  await expect(page.getByRole("radio", { name: "iCloud" })).toHaveCount(0);
});

test("changes the Kladde password of a connected iCloud account with a new recovery key", async ({
  page,
}) => {
  await startWith(page, { offered: true, account: "available", exists: true });
  await openIcloudFromStart(page);
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Mit iCloud verbinden" }).click();
  await expect(page.locator(".accountcard")).toContainText("iCloud");
  await page.getByRole("button", { name: "Passwort ändern" }).click();
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill("ein neuer langer satz");
  await page
    .locator("form")
    .getByRole("button", { name: "Passwort ändern" })
    .click();
  await expect(page.locator(".phrase")).toBeVisible();
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill("ein neuer langer satz");
  await page.getByLabel("Wort 3").fill("wort3");
  await page.getByLabel("Wort 16").fill("wort16");
  await page
    .locator("form")
    .getByRole("button", { name: "Passwort ändern" })
    .click();
  await expect(page.locator(".phrase")).toHaveCount(0);
  const stored = await page.evaluate(() =>
    localStorage.getItem("kladde-test-icloud"),
  );

  expect(JSON.parse(stored ?? "{}").rotated).toBe(true);
});

test("removes a device from iCloud only with a new Kladde password", async ({
  page,
}) => {
  await startWith(page, { offered: true, account: "available", exists: true });
  await openIcloudFromStart(page);
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.getByRole("button", { name: "Mit iCloud verbinden" }).click();
  await expect(page.locator(".accountcard")).toContainText("iCloud");
  await page.getByRole("button", { name: "Geräte" }).click();
  await page.getByRole("button", { name: "Entfernen", exact: true }).click();
  await expect(
    page.getByText("Entferne das Gerät zuerst aus deinem Apple Account"),
  ).toBeVisible();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Entfernen" })
    .click();
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill(PASSWORD);
  await page
    .locator("form")
    .getByRole("button", { name: "Gerät entfernen" })
    .click();
  await expect(page.getByRole("alert")).toContainText(
    "das sich vom bisherigen unterscheidet",
  );
  await expect(page.locator(".phrase")).toHaveCount(0);
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill("ein neuer langer satz");
  await page
    .locator("form")
    .getByRole("button", { name: "Gerät entfernen" })
    .click();
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill("ein neuer langer satz");
  await page.getByLabel("Wort 3").fill("wort3");
  await page.getByLabel("Wort 16").fill("wort16");
  await page
    .locator("form")
    .getByRole("button", { name: "Gerät entfernen" })
    .click();
  await expect(page.locator(".phrase")).toHaveCount(0);
  const stored = await page.evaluate(() =>
    localStorage.getItem("kladde-test-icloud"),
  );

  expect(JSON.parse(stored ?? "{}").rotated).toBe(true);
});
