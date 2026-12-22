import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "The Drive is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

function filePicker(page: Page) {
  return page.locator(".drivebar input[type=file]:not([webkitdirectory])");
}

async function keepOnlyMarked(page: Page) {
  await page.evaluate(() =>
    localStorage.setItem(
      "kladde-test-offline",
      JSON.stringify({ mode: "marked" }),
    ),
  );
}

async function menuOf(page: Page, name: string) {
  await rows(page).filter({ hasText: name }).click({ button: "right" });
}

test("keeps marked folders and their files offline", async ({ page }) => {
  await keepOnlyMarked(page);
  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Reise");
  await page.keyboard.press("Enter");
  await filePicker(page).setInputFiles([
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await expect(rows(page)).toHaveText([/Reise/, /Notiz\.txt/]);

  await menuOf(page, "Reise");
  await page.getByText("Offline verfügbar machen", { exact: true }).click();
  await expect(
    rows(page)
      .filter({ hasText: "Reise" })
      .getByRole("img", { name: "Offline verfügbar" }),
  ).toBeVisible();
  await expect(
    rows(page)
      .filter({ hasText: "Notiz.txt" })
      .getByRole("img", { name: "Offline verfügbar" }),
  ).toHaveCount(0);

  await rows(page).filter({ hasText: "Reise" }).dblclick();
  await filePicker(page).setInputFiles([
    {
      name: "Ticket.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.alloc(9),
    },
  ]);
  await expect(
    rows(page)
      .filter({ hasText: "Ticket.pdf" })
      .getByRole("img", { name: "Offline verfügbar" }),
  ).toBeVisible();
  await menuOf(page, "Ticket.pdf");
  await expect(
    page.getByRole("menuitem", { name: "Offline verfügbar über den Ordner" }),
  ).toBeDisabled();
  await page.keyboard.press("Escape");

  await page.keyboard.press("Meta+[");
  await menuOf(page, "Reise");
  await page.getByText("Nicht mehr offline behalten", { exact: true }).click();
  await expect(
    rows(page).getByRole("img", { name: "Offline verfügbar" }),
  ).toHaveCount(0);
});

test("offers no pins while every file stays offline", async ({ page }) => {
  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await menuOf(page, "Notiz.txt");
  await expect(
    page.getByText("In den Papierkorb", { exact: true }),
  ).toBeVisible();
  await expect(
    page.getByText("Offline verfügbar machen", { exact: true }),
  ).toHaveCount(0);
});

test("lists the files kept on this device", async ({ page }) => {
  await keepOnlyMarked(page);
  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Hier.txt", mimeType: "text/plain", buffer: Buffer.from("a") },
    { name: "Wolke.txt", mimeType: "text/plain", buffer: Buffer.from("b") },
  ]);
  await expect(rows(page)).toHaveCount(2);
  const cloud = await rows(page)
    .filter({ hasText: "Wolke.txt" })
    .getAttribute("data-id");

  await page.evaluate(
    (doc) =>
      localStorage.setItem(
        "kladde-test-file-states",
        JSON.stringify({ [doc as string]: "cloud" }),
      ),
    cloud,
  );
  await page.getByRole("button", { name: "Offline verfügbar" }).click();

  const list = page.getByRole("list", { name: "Offline verfügbar" });

  await expect(list.getByRole("listitem")).toHaveCount(1);
  await expect(list).toContainText("Hier.txt");
  await expect(page.locator(".drivecrumbs")).toContainText("Offline verfügbar");
});

test("chooses what stays offline and clears the cache in the settings", async ({
  page,
}) => {
  const storage = page.locator(".drivestorage");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await page.evaluate(() =>
    localStorage.setItem(
      "kladde-test-offline-usage",
      JSON.stringify({ offline: 5_000_000_000, cached: 1_200_000_000 }),
    ),
  );
  await page
    .locator("aside")
    .getByRole("button", { name: "Einstellungen", exact: true })
    .click();
  await page
    .locator(".settingspanel")
    .getByRole("button", { name: "Drive", exact: true })
    .click();
  await expect(storage).toContainText("Offline verfügbar5 GB");
  await expect(storage).toContainText("Zwischenspeicher1,2 GB");
  await expect(storage.getByRole("radio", { name: "Alle" })).toHaveAttribute(
    "aria-checked",
    "true",
  );

  await storage.getByRole("radio", { name: "Nur markierte" }).click();
  await expect(
    storage.getByRole("radio", { name: "Nur markierte" }),
  ).toHaveAttribute("aria-checked", "true");
  expect(
    await page.evaluate(() => localStorage.getItem("kladde-test-offline")),
  ).toContain('"mode":"marked"');

  await storage
    .getByRole("button", { name: "Zwischenspeicher leeren" })
    .click();
  await page
    .locator(".panel.ask")
    .getByRole("button", { name: "Zwischenspeicher leeren" })
    .click();
  await expect(storage).toContainText("Zwischenspeicher0 Byte");
  await expect(
    storage.getByRole("button", { name: "Zwischenspeicher leeren" }),
  ).toBeHidden();
});

test("shows files as away once the cache was cleared", async ({ page }) => {
  await keepOnlyMarked(page);
  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  const cloud = rows(page).getByRole("img", { name: "Nur auf dem Server" });
  const file = await rows(page).first().getAttribute("data-id");

  await expect(cloud).toHaveCount(0);
  await page.evaluate((doc) => {
    localStorage.setItem(
      "kladde-test-offline-usage",
      JSON.stringify({ offline: 0, cached: 1_200_000_000 }),
    );
    localStorage.setItem(
      "kladde-test-file-states",
      JSON.stringify({ [doc!]: "cloud" }),
    );
  }, file);
  await page
    .locator("aside")
    .getByRole("button", { name: "Einstellungen", exact: true })
    .click();
  await page
    .locator(".settingspanel")
    .getByRole("button", { name: "Drive", exact: true })
    .click();
  const storage = page.locator(".drivestorage");

  await storage
    .getByRole("button", { name: "Zwischenspeicher leeren" })
    .click();
  await page
    .locator(".panel.ask")
    .getByRole("button", { name: "Zwischenspeicher leeren" })
    .click();
  await expect(storage).toContainText("Zwischenspeicher0 Byte");
  await page.keyboard.press("Escape");
  await expect(storage).toHaveCount(0);
  await expect(cloud).toHaveCount(1);
});
