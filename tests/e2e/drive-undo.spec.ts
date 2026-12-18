import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "Shortcuts are on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
  await page.keyboard.press("Meta+Shift+D");
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function upload(page: Page, ...names: string[]) {
  await page
    .locator(".drivebar input[type=file]:not([webkitdirectory])")
    .setInputFiles(
      names.map((name) => ({
        name,
        mimeType: "text/plain",
        buffer: Buffer.from(name),
      })),
    );
  await expect(rows(page)).toHaveCount(names.length);
}

test("takes a rename back with ⌘Z and redoes it with ⇧⌘Z", async ({ page }) => {
  await upload(page, "Alt.txt");
  await rows(page).first().click();
  await page.keyboard.press("Enter");
  await page.getByRole("dialog").getByRole("textbox").fill("Neu.txt");
  await page.keyboard.press("Enter");
  await expect(rows(page)).toHaveText([/Neu\.txt/]);

  await rows(page).first().click();
  await page.keyboard.press("Meta+z");
  await expect(rows(page)).toHaveText([/Alt\.txt/]);
  await expect(page.locator(".toast")).toContainText("Rückgängig gemacht");
  await page.keyboard.press("Meta+Shift+z");
  await expect(rows(page)).toHaveText([/Neu\.txt/]);
});

test("brings trashed files back from the toast", async ({ page }) => {
  await upload(page, "a.txt", "b.txt");
  await rows(page).filter({ hasText: "a.txt" }).click();
  await page.keyboard.press("Meta+Backspace");
  await expect(rows(page)).toHaveText([/b\.txt/]);

  const toast = page.locator(".toast");

  await expect(toast).toContainText("1 in den Papierkorb gelegt");
  await toast.getByRole("button", { name: "Rückgängig" }).click();
  await expect(rows(page)).toHaveText([/a\.txt/, /b\.txt/]);
});

test("undoes a move into another folder", async ({ page }) => {
  await upload(page, "Brief.txt");
  await rows(page).first().click({ button: "right" });
  await page.getByText("Verschieben nach …", { exact: true }).click();
  const sheet = page.getByRole("dialog", { name: "Verschieben nach …" });

  await sheet.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").last().getByRole("textbox").fill("Archiv");
  await page.keyboard.press("Enter");
  await sheet.getByRole("button", { name: "Hierher verschieben" }).click();
  await expect(rows(page)).toHaveText([/Archiv/]);

  await rows(page).first().click();
  await page.keyboard.press("Meta+z");
  await expect(rows(page)).toHaveText([/Archiv/, /Brief\.txt/]);
});
