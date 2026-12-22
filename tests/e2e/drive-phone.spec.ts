import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(
    !info.project.name.includes("iphone"),
    "The Drive tab is on the phone",
  );
  await page.goto("/?iphone");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function openDriveTab(page: Page) {
  await page.locator("nav.bottom").getByRole("button", { name: "Drive" }).tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Drive");
}

async function newFolder(page: Page, name: string) {
  await page.locator(".bottomadd").tap();
  await page.getByRole("menuitem", { name: "Neuer Ordner" }).tap();
  await page.getByRole("dialog").getByRole("textbox").fill(name);
  await page.keyboard.press("Enter");
}

test("opens the Drive tab, walks into a folder and back", async ({ page }) => {
  await openDriveTab(page);
  await expect(page.getByRole("radio", { name: "Alle" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await newFolder(page, "Reise");
  await expect(rows(page)).toHaveText([/Reise/]);

  await rows(page).first().tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Reise");
  await expect(page.locator("header.top")).toContainText("Reise");
  await expect(page.getByRole("radio", { name: "Alle" })).toHaveCount(0);

  const chooser = page.waitForEvent("filechooser");

  await page.locator(".bottomadd").tap();
  await page.getByRole("menuitem", { name: "Dateien" }).tap();
  await (
    await chooser
  ).setFiles([
    { name: "Plan.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await expect(rows(page)).toHaveText([/Plan\.txt/]);
  await expect(rows(page).first()).toContainText(/5 Byte · Heute/);

  await page
    .locator("header.top")
    .getByRole("button", { name: "Zurück" })
    .tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Drive");
  await expect(rows(page)).toHaveText([/Reise/]);
});

test("switches between all, recent and offline files", async ({ page }) => {
  await openDriveTab(page);
  await page.getByRole("radio", { name: "Zuletzt" }).tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Zuletzt");
  await page.getByRole("radio", { name: "Offline" }).tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText(
    "Offline verfügbar",
  );
  await page.getByRole("radio", { name: "Alle" }).tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Drive");
});

test("opens recent and offline files with the hand as the first tool", async ({
  page,
}) => {
  await openDriveTab(page);
  const chooser = page.waitForEvent("filechooser");

  await page.locator(".bottomadd").tap();
  await page.getByRole("menuitem", { name: "Dateien" }).tap();
  await (
    await chooser
  ).setFiles([
    {
      name: "Vertrag.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.from("%PDF-1.4\n"),
    },
  ]);
  await expect(rows(page)).toHaveText([/Vertrag\.pdf/]);

  for (const section of ["Zuletzt", "Offline"]) {
    await page.getByRole("radio", { name: section }).tap();
    await page.getByRole("listitem").getByText("Vertrag.pdf").tap();
    const viewer = page.getByRole("dialog", { name: "Vertrag.pdf" });

    await viewer.getByRole("button", { name: "Bearbeiten" }).tap();
    await expect(
      viewer.getByRole("button", { name: "Auswählen und verschieben" }),
    ).toHaveAttribute("aria-pressed", "true");
    await viewer.getByRole("button", { name: "Schließen" }).tap();
    await expect(viewer).toHaveCount(0);
  }
});

test("changes layout and sort from the folder menu", async ({ page }) => {
  await openDriveTab(page);
  await newFolder(page, "Fotos");
  await page
    .locator("header.top")
    .getByRole("button", { name: "Ordneraktionen" })
    .tap();
  await expect(page.getByRole("menuitem", { name: "Name" })).toBeVisible();
  await page.getByRole("menuitem", { name: "Raster" }).tap();
  await expect(page.locator(".drivegridbox")).toBeVisible();
});

test("keeps the notebook add menu outside the Drive", async ({ page }) => {
  await page.locator(".bottomadd").tap();
  await expect(
    page.getByRole("menuitem", { name: "Neuer Ordner" }),
  ).toHaveCount(0);
});

async function addFiles(page: Page, names: string[]) {
  const chooser = page.waitForEvent("filechooser");

  await page.locator(".bottomadd").tap();
  await page.getByRole("menuitem", { name: "Dateien" }).tap();
  await (
    await chooser
  ).setFiles(
    names.map((name) => ({
      name,
      mimeType: "text/plain",
      buffer: Buffer.from(name),
    })),
  );
  await expect(rows(page)).toHaveCount(names.length);
}

async function swipe(page: Page, name: string, distance: number) {
  const row = rows(page).filter({ hasText: name });
  const box = await row.boundingBox();

  if (!box) throw Error("Row not shown");
  const y = box.y + box.height / 2;
  const x = box.x + box.width / 2;
  const touch = { pointerType: "touch", pointerId: 7, isPrimary: true };

  await row.dispatchEvent("pointerdown", { ...touch, clientX: x, clientY: y });
  await row.dispatchEvent("pointermove", {
    ...touch,
    clientX: x + distance / 2,
    clientY: y,
  });
  await row.dispatchEvent("pointermove", {
    ...touch,
    clientX: x + distance,
    clientY: y,
  });
  await row.dispatchEvent("pointerup", {
    ...touch,
    clientX: x + distance,
    clientY: y,
  });
}

test("swipes a row open to trash or pin it", async ({ page }) => {
  await openDriveTab(page);
  await addFiles(page, ["A.txt", "B.txt"]);

  await swipe(page, "B.txt", -140);
  await page
    .locator(".driveswipe", { hasText: "B.txt" })
    .getByRole("button", { name: "Löschen" })
    .tap();
  await expect(rows(page)).toHaveText([/A\.txt/]);

  await swipe(page, "A.txt", 70);
  await page
    .locator(".driveswipe", { hasText: "A.txt" })
    .getByRole("button", { name: "Offline", exact: true })
    .tap();
  await expect(
    rows(page).first().getByRole("img", { name: "Offline verfügbar" }),
  ).toBeVisible();
});

test("selects files and trashes them from the tool bar", async ({ page }) => {
  await openDriveTab(page);
  await addFiles(page, ["A.txt", "B.txt", "C.txt"]);
  await page
    .locator("header.top")
    .getByRole("button", { name: "Ordneraktionen" })
    .tap();
  await page.getByRole("menuitem", { name: "Auswählen" }).tap();

  const tools = page.locator(".drivephonetools");

  await expect(
    tools.getByRole("button", { name: "Verschieben" }),
  ).toBeDisabled();
  await rows(page).filter({ hasText: "A.txt" }).tap();
  await rows(page).filter({ hasText: "C.txt" }).tap();
  await expect(rows(page).filter({ hasText: "A.txt" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await expect(tools.getByRole("button", { name: "Teilen" })).toBeDisabled();
  await tools.getByRole("button", { name: "In den Papierkorb" }).tap();
  await expect(rows(page)).toHaveText([/B\.txt/]);
  await expect(tools).toHaveCount(0);
});

test("holds a row for its actions and shows its info", async ({ page }) => {
  await openDriveTab(page);
  await addFiles(page, ["Bericht.txt"]);
  await rows(page).first().click({ button: "right" });

  const sheet = page.locator(".driveactions");

  await expect(
    sheet.getByRole("menuitem", { name: "Umbenennen" }),
  ).toBeVisible();
  await sheet.getByRole("menuitem", { name: "Informationen" }).tap();
  await expect(page.locator(".driveinfosheet")).toContainText("Bericht.txt");
});

test("pulls the list down to sync the Drive", async ({ page }) => {
  await openDriveTab(page);
  const view = page.locator(".driveview");
  const box = await view.boundingBox();

  if (!box) throw Error("Drive not shown");
  const top = box.y + 160;
  const touch = (y: number) => ({
    identifier: 3,
    clientX: box.x + box.width / 2,
    clientY: y,
  });

  await view.dispatchEvent("touchstart", {
    touches: [touch(top)],
    changedTouches: [touch(top)],
  });
  await view.dispatchEvent("touchmove", {
    touches: [touch(top + 220)],
    changedTouches: [touch(top + 220)],
  });
  await expect(page.locator(".drivepull")).toHaveCSS("height", "90px");
  await view.dispatchEvent("touchend", {
    touches: [],
    changedTouches: [touch(top + 220)],
  });
  await expect(page.locator(".drivepull")).toHaveCount(0);
});

test("files shared into the Drive land in its inbox", async ({ page }) => {
  await page.evaluate(() => {
    localStorage.setItem(
      "kladde-test-shared-drive",
      JSON.stringify([
        {
          id: "1b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d",
          name: "Strand.txt",
          type: "text/plain",
          modified: 1700000000000,
          text: "Sand und Meer",
        },
        {
          id: "2b2c3d4e-5f60-4a1b-8c2d-3e4f5a6b7c8d",
          name: "Liste.txt",
          type: "text/plain",
          modified: 1700000000000,
          text: "Sonnencreme",
        },
      ]),
    );
    window.dispatchEvent(new Event("focus"));
  });
  await expect(
    page.getByText("2 Elemente in „Eingang“ gesichert"),
  ).toBeVisible();
  expect(
    await page.evaluate(() => localStorage.getItem("kladde-test-shared-drive")),
  ).toBe("[]");

  await openDriveTab(page);
  await expect(rows(page)).toHaveText([/Eingang/]);
  await rows(page).first().click({ button: "right" });

  const sheet = page.locator(".driveactions");

  await expect(sheet.getByRole("menuitem", { name: "Öffnen" })).toBeVisible();
  await expect(sheet.getByRole("menuitem", { name: "Umbenennen" })).toHaveCount(
    0,
  );
  await expect(
    sheet.getByRole("menuitem", { name: "In den Papierkorb" }),
  ).toHaveCount(0);
  await page.keyboard.press("Escape");

  await rows(page).first().tap();
  await expect(page.locator(".drivephonehead h1")).toHaveText("Eingang");
  await expect(rows(page)).toHaveText([/Liste\.txt/, /Strand\.txt/]);
});
