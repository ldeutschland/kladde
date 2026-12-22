import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "The Drive is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
  await page.keyboard.press("Meta+Shift+D");
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function upload(page: Page, name: string, text: string) {
  await page
    .locator(".drivebar input[type=file]:not([webkitdirectory])")
    .setInputFiles([
      { name, mimeType: "text/plain", buffer: Buffer.from(text) },
    ]);
  await expect(rows(page).filter({ hasText: name })).toBeVisible();
}

async function versions(page: Page, name: string) {
  const inspector = page.getByRole("complementary", { name: "Informationen" });

  await rows(page).filter({ hasText: name }).click();
  if (!(await inspector.isVisible())) await page.keyboard.press("Meta+I");

  return inspector;
}

test("uploads a new version from the menu and keeps the name", async ({
  page,
}) => {
  await upload(page, "Bericht.txt", "eins");
  await rows(page)
    .filter({ hasText: "Bericht.txt" })
    .click({ button: "right" });
  const chooser = page.waitForEvent("filechooser");

  await page.getByText("Neue Version hochladen …", { exact: true }).click();
  await (
    await chooser
  ).setFiles([
    {
      name: "anders.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("zwei!"),
    },
  ]);

  await expect(await versions(page, "Bericht.txt")).toContainText("Versionen2");
  await expect(rows(page)).toHaveText([/Bericht\.txt/]);
  await rows(page).filter({ hasText: "Bericht.txt" }).dblclick();
  await expect(page.locator(".drivetext")).toHaveText("zwei!");
});

test("a file dropped on a file row becomes its next version", async ({
  page,
}) => {
  await upload(page, "Notiz.txt", "alt");
  const row = rows(page).filter({ hasText: "Notiz.txt" });

  await row.evaluate((element) => {
    const transfer = new DataTransfer();

    transfer.items.add(new File(["neu"], "Notiz.txt", { type: "text/plain" }));
    const send = (type: string, target: Element) =>
      target.dispatchEvent(
        new DragEvent(type, {
          bubbles: true,
          cancelable: true,
          dataTransfer: transfer,
        }),
      );

    send("dragover", element.closest("[role=listbox]")!);
    for (const type of ["dragenter", "dragover", "drop"]) send(type, element);
  });
  await expect(page.locator("[data-drop]")).toHaveCount(0);

  await expect(await versions(page, "Notiz.txt")).toContainText("Versionen2");
  await expect(rows(page)).toHaveText([/Notiz\.txt/]);
  await rows(page).filter({ hasText: "Notiz.txt" }).dblclick();
  await expect(page.locator(".drivetext")).toHaveText("neu");
});

async function newVersion(page: Page, name: string, text: string) {
  await rows(page).filter({ hasText: name }).click({ button: "right" });
  const chooser = page.waitForEvent("filechooser");

  await page.getByText("Neue Version hochladen …", { exact: true }).click();
  await (
    await chooser
  ).setFiles([{ name, mimeType: "text/plain", buffer: Buffer.from(text) }]);
}

test("lists, previews, restores and deletes versions", async ({ page }) => {
  const panel = page.getByRole("dialog", { name: "Versionen von „Plan.txt“" });
  const listed = panel
    .getByRole("list", { name: "Versionen" })
    .getByRole("listitem");

  await upload(page, "Plan.txt", "eins");
  await newVersion(page, "Plan.txt", "zwei");
  await expect(await versions(page, "Plan.txt")).toContainText("Versionen2");
  await newVersion(page, "Plan.txt", "drei");
  await expect(await versions(page, "Plan.txt")).toContainText("Versionen3");

  await rows(page).filter({ hasText: "Plan.txt" }).click({ button: "right" });
  await page.getByText("Versionen …", { exact: true }).click();
  await expect(listed).toHaveCount(3);
  await expect(listed.first()).toContainText("Aktuell");
  await expect(
    listed.first().getByRole("button", { name: /^Wiederherstellen/ }),
  ).toHaveCount(0);

  await listed
    .last()
    .getByRole("button", { name: /^Vorschau/ })
    .click();
  await expect(page.locator(".drivetext")).toHaveText("eins");
  await page.keyboard.press("Escape");

  await listed
    .last()
    .getByRole("button", { name: /^Wiederherstellen/ })
    .click();
  await expect(listed).toHaveCount(4);
  await listed
    .first()
    .getByRole("button", { name: /^Vorschau/ })
    .click();
  await expect(page.locator(".drivetext")).toHaveText("eins");
  await page.keyboard.press("Escape");

  await listed
    .nth(2)
    .getByRole("button", { name: /^Diese und ältere löschen/ })
    .click();
  await page
    .locator(".panel.ask")
    .getByRole("button", { name: "Löschen" })
    .click();
  await expect(listed).toHaveCount(2);
});

test("keeps fewer versions after a change in the settings", async ({
  page,
}) => {
  const storage = page.locator(".drivestorage");

  await upload(page, "Notiz.txt", "eins");
  await page
    .locator("aside")
    .getByRole("button", { name: "Einstellungen", exact: true })
    .click();
  await page
    .locator(".settingspanel")
    .getByRole("button", { name: "Drive", exact: true })
    .click();
  await expect(
    storage.getByRole("button", { name: "Versionen behalten" }),
  ).toContainText("30 Tage");
  await storage.getByRole("button", { name: "Versionen behalten" }).click();
  await page.getByRole("option", { name: "7 Tage" }).click();
  await storage.getByRole("button", { name: "Höchstens" }).click();
  await page.getByRole("option", { name: "5", exact: true }).click();
  await expect(
    storage.getByRole("button", { name: "Höchstens" }),
  ).toContainText("5");
  await storage.getByRole("button", { name: "Versionen behalten" }).click();
  await page.getByRole("option", { name: "Aus" }).click();
  await expect(storage.getByRole("button", { name: "Höchstens" })).toHaveCount(
    0,
  );
});

async function conflict(page: Page, name: string) {
  await page.evaluate(async (name) => {
    const loaded = performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .find((url) => new URL(url).pathname === "/src/drive/useDrive.ts");
    const { existingDrive } = await import(loaded ?? "/src/drive/useDrive.ts");
    const { fileState } = await import("/src/drive/revisions.ts");
    const drive = (await existingDrive())!;
    const listed = [...drive.pages.values()].find((p) => p.title === name)!;
    const entry = await drive.load(listed.id);
    const current = fileState(entry).current!;
    const files = entry.doc.getMap<Record<string, unknown>>("files");

    files.set(crypto.randomUUID(), {
      ...files.get(current.id)!,
      at: current.at - 1,
      size: 4,
      by: "iphone",
    });
    await drive.flush();
  }, name);
  await versions(page, name);
}

test("resolves a conflict by keeping one version", async ({ page }) => {
  const inspector = page.getByRole("complementary", { name: "Informationen" });
  const banner = inspector.getByRole("region", { name: "Konflikt" });

  await upload(page, "Brief.txt", "eins");
  await newVersion(page, "Brief.txt", "zwei");
  await expect(await versions(page, "Brief.txt")).toContainText("Versionen2");
  await conflict(page, "Brief.txt");

  await expect(banner).toContainText("gleichzeitig geändert");
  await expect(
    banner.getByRole("button", { name: /^Diese behalten/ }),
  ).toHaveCount(2);
  await banner.getByRole("button", { name: /iPhone$/ }).click();
  await expect(banner).toHaveCount(0);
  await expect(inspector).toContainText("Versionen3");
  await expect(
    rows(page)
      .filter({ hasText: "Brief.txt" })
      .getByRole("img", { name: "Konflikt" }),
  ).toHaveCount(0);
});

async function fillVersions(page: Page, name: string) {
  await page.evaluate(async (name) => {
    const loaded = performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .find((url) => new URL(url).pathname === "/src/drive/useDrive.ts");
    const { existingDrive } = await import(loaded ?? "/src/drive/useDrive.ts");
    const { MAX_REVISIONS, fileState } =
      await import("/src/drive/revisions.ts");
    const drive = (await existingDrive())!;
    const listed = [...drive.pages.values()].find((p) => p.title === name)!;
    const entry = await drive.load(listed.id);
    const files = entry.doc.getMap<Record<string, unknown>>("files");
    const { current } = fileState(entry);

    while (files.size < MAX_REVISIONS)
      files.set(crypto.randomUUID(), {
        ...files.get(current!.id)!,
        at: current!.at - 1 - files.size,
        dropped: true,
      });
    await drive.flush();
  }, name);
}

test("tells in words why a conflict cannot be resolved", async ({ page }) => {
  const inspector = page.getByRole("complementary", { name: "Informationen" });
  const banner = inspector.getByRole("region", { name: "Konflikt" });

  await upload(page, "Liste.txt", "eins");
  await newVersion(page, "Liste.txt", "zwei");
  await conflict(page, "Liste.txt");
  await fillVersions(page, "Liste.txt");
  await banner.getByRole("button", { name: /iPhone$/ }).click();

  await expect(banner.getByRole("alert")).toHaveText(
    /^Diese Datei hat zu viele Versionen/,
  );
});

test("keeps both sides of a conflict as two files", async ({ page }) => {
  const inspector = page.getByRole("complementary", { name: "Informationen" });

  await upload(page, "Plan.txt", "eins");
  await newVersion(page, "Plan.txt", "zwei");
  await expect(await versions(page, "Plan.txt")).toContainText("Versionen2");
  await conflict(page, "Plan.txt");
  await inspector.getByRole("button", { name: "Beide behalten" }).click();

  await expect(rows(page)).toHaveText([
    /^Plan \(Konflikt iPhone \d+\.\d+\.\)\.txt/,
    /^Plan\.txt/,
  ]);
  await expect(inspector.getByRole("region", { name: "Konflikt" })).toHaveCount(
    0,
  );
});

test("shows a conflict in the preview of a recent file", async ({ page }) => {
  await upload(page, "Notiz.txt", "eins");
  await newVersion(page, "Notiz.txt", "zwei");
  await expect(await versions(page, "Notiz.txt")).toContainText("Versionen2");
  await conflict(page, "Notiz.txt");
  await page.getByRole("button", { name: "Zuletzt", exact: true }).click();
  await page
    .getByRole("list", { name: "Zuletzt" })
    .getByRole("button", { name: "Notiz.txt", exact: true })
    .click();

  await expect(
    page
      .getByRole("dialog", { name: "Notiz.txt" })
      .getByRole("region", { name: "Konflikt" }),
  ).toBeVisible();
});

test("keeps an open PDF editable when another device adds a version", async ({
  page,
}) => {
  await page
    .locator(".drivebar input[type=file]:not([webkitdirectory])")
    .setInputFiles([
      {
        name: "Vertrag.pdf",
        mimeType: "application/pdf",
        buffer: Buffer.from("%PDF-1.4\n"),
      },
    ]);
  const row = rows(page).filter({ hasText: "Vertrag.pdf" });

  await row.dblclick();
  const viewer = page.getByRole("dialog", { name: "Vertrag.pdf" });
  const edit = viewer.getByRole("button", { name: "Bearbeiten" });

  await expect(edit).toBeVisible();
  await page.evaluate(async () => {
    const loaded = performance
      .getEntriesByType("resource")
      .map((entry) => entry.name)
      .find((url) => new URL(url).pathname === "/src/drive/useDrive.ts");
    const { existingDrive } = await import(loaded ?? "/src/drive/useDrive.ts");
    const { replaceFile } = await import("/src/drive/drive.ts");
    const drive = (await existingDrive())!;
    const [file] = [...drive.pages.values()].filter((p) => p.kind === "file");
    const larger = "%PDF-1.7\n" + " ".repeat(5000);

    await replaceFile(drive, file.id, new File([larger], "Neu.pdf"));
  });
  await expect(
    page.getByRole("option", { name: "Vertrag.pdf", includeHidden: true }),
  ).toContainText("5 kB");
  await expect(edit).toBeVisible();
});
