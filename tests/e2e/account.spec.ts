import { test, expect, type Page } from "@playwright/test";

const PASSWORD = "ein langer satz als passwort";
const NEXT_PASSWORD = "ein neuer langer satz";

async function openRelayAccount(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: "Eigener Kladde-Server" }).click();
  await page.getByLabel("Server").fill("https://sync.example.org");
  await page.getByLabel("Benutzername").fill("test");
  await page.getByLabel("Passwort", { exact: true }).fill(PASSWORD);
  await page.locator("form").getByRole("button", { name: "Anmelden" }).click();
  await expect(page.locator(".accountcard")).toContainText("test");
}

async function submitRemoval(page: Page, password: string) {
  await page.getByLabel("Bisheriges Passwort").fill(PASSWORD);
  await page.getByLabel("Neues Passwort").fill(password);
  await page
    .locator("form")
    .getByRole("button", { name: "Gerät entfernen" })
    .click();
}

test("removes a device from the own server only with a new password", async ({
  page,
}) => {
  await openRelayAccount(page);
  await page.getByRole("button", { name: "Geräte" }).click();
  await page.getByRole("button", { name: "Entfernen", exact: true }).click();
  await expect(page.getByText("du vergibst ein neues Passwort")).toBeVisible();
  await page
    .getByRole("dialog")
    .getByRole("button", { name: "Entfernen" })
    .click();
  await submitRemoval(page, PASSWORD);
  await expect(page.getByRole("alert")).toContainText(
    "das sich vom bisherigen unterscheidet",
  );
  await expect(page.locator(".phrase")).toHaveCount(0);
  await submitRemoval(page, NEXT_PASSWORD);
  await expect(page.locator(".phrase")).toBeVisible();
  await page.getByLabel("Wort 3").fill("wort3");
  await page.getByLabel("Wort 16").fill("wort16");
  await submitRemoval(page, NEXT_PASSWORD);
  await expect(page.locator(".phrase")).toHaveCount(0);
  const stored = await page.evaluate(() =>
    localStorage.getItem("kladde-test-sync"),
  );

  expect(JSON.parse(stored ?? "{}").rotated).toBe(true);
});
