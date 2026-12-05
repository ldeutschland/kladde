import { test, expect } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "The Drive is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

test("keeps folders and files in the Drive across a reload", async ({
  page,
}) => {
  const list = page.getByRole("listbox", { name: "Drive" });
  const rows = list.getByRole("option");

  await page
    .locator("aside")
    .getByRole("button", { name: /^Drive/ })
    .click();
  await expect(
    page.getByText("Dateien hierher ziehen oder hochladen"),
  ).toBeVisible();
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Rechnungen");
  await page.keyboard.press("Enter");
  await page.locator(".drivebar input[type=file]").setInputFiles([
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
    {
      name: "Scan.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.alloc(3000),
    },
  ]);
  await expect(rows).toHaveText([/Rechnungen/, /Notiz\.txt/, /Scan\.pdf/]);
  await rows.filter({ hasText: "Rechnungen" }).dblclick();
  await expect(page.locator(".drivecrumbs")).toContainText("Rechnungen");
  await expect(page.getByText("Dieser Ordner ist leer")).toBeVisible();
  await page.keyboard.press("Meta+[");
  await rows.filter({ hasText: "Notiz.txt" }).click({ button: "right" });
  await page.getByText("Umbenennen", { exact: true }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Einkauf.txt");
  await page.keyboard.press("Enter");
  await rows.filter({ hasText: "Scan.pdf" }).click({ button: "right" });
  await page.getByText("In den Papierkorb", { exact: true }).click();
  await expect(rows).toHaveText([/Rechnungen/, /Einkauf\.txt/]);
  await rows.filter({ hasText: "Einkauf.txt" }).dblclick();
  await expect(page.locator(".drivetext")).toHaveText("Hallo");
  await page.keyboard.press("Escape");
  await page
    .getByRole("button", { name: "Papierkorb", exact: true })
    .last()
    .click();
  const trashed = page.getByRole("list", { name: "Papierkorb" });

  await expect(trashed).toContainText("Scan.pdf");
  await page
    .getByRole("button", { name: "Wiederherstellen: Scan.pdf" })
    .click();
  await expect(
    page.getByText("Gelöschte Dateien und Ordner landen hier"),
  ).toBeVisible();
  await page.getByRole("button", { name: "Drive", exact: true }).last().click();
  await expect(rows).toHaveText([/Rechnungen/, /Einkauf\.txt/, /Scan\.pdf/]);
  await page.reload();
  await page.locator(".brand").waitFor();
  await page.keyboard.press("Meta+Shift+D");
  await expect(rows).toHaveText([/Rechnungen/, /Einkauf\.txt/, /Scan\.pdf/]);
});
