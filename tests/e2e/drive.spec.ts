import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "The Drive is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

function filePicker(page: Page) {
  return page.locator(".drivebar input[type=file]:not([webkitdirectory])");
}

function folderOnDisk(root: string) {
  mkdirSync(join(root, "Tag 1"), { recursive: true });
  writeFileSync(join(root, "notiz.txt"), "eins");
  writeFileSync(join(root, "Tag 1", "plan.txt"), "zwei");
  writeFileSync(join(root, ".DS_Store"), "x");

  return root;
}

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
  await filePicker(page).setInputFiles([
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

test("uploads folders, selects several items and moves them by drag", async ({
  page,
}) => {
  const list = page.getByRole("listbox", { name: "Drive" });
  const rows = list.getByRole("option");
  const crumbs = page.locator(".drivecrumbs");

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Archiv");
  await page.keyboard.press("Enter");
  await page
    .locator(".drivebar input[webkitdirectory]")
    .setInputFiles(folderOnDisk(test.info().outputPath("Urlaub")));
  await filePicker(page).setInputFiles([
    { name: "a.txt", mimeType: "text/plain", buffer: Buffer.from("a") },
    { name: "b.txt", mimeType: "text/plain", buffer: Buffer.from("b") },
  ]);
  await expect(rows).toHaveText([/Archiv/, /Urlaub/, /a\.txt/, /b\.txt/]);
  await rows.filter({ hasText: "Urlaub" }).dblclick();
  await expect(rows).toHaveText([/Tag 1/, /notiz\.txt/]);
  await page.keyboard.press("Meta+[");
  await rows.filter({ hasText: "a.txt" }).click();
  await rows.filter({ hasText: "b.txt" }).click({ modifiers: ["Meta"] });
  await expect(
    page.getByRole("toolbar", { name: "2 ausgewählt" }),
  ).toBeVisible();
  await rows
    .filter({ hasText: "b.txt" })
    .dragTo(rows.filter({ hasText: "Archiv" }));
  await expect(rows).toHaveText([/Archiv/, /Urlaub/]);
  await rows.filter({ hasText: "Archiv" }).dblclick();
  await expect(rows).toHaveText([/a\.txt/, /b\.txt/]);
  await expect(page.getByRole("toolbar", { name: /ausgewählt/ })).toBeHidden();
  await rows
    .filter({ hasText: "a.txt" })
    .dragTo(crumbs.getByRole("button", { name: "Drive" }));
  await expect(rows).toHaveText([/b\.txt/]);
  await crumbs.getByRole("button", { name: "Drive" }).click();
  await expect(rows).toHaveText([/Archiv/, /Urlaub/, /a\.txt/]);
  await rows.filter({ hasText: "a.txt" }).click();
  await page.keyboard.press("Meta+A");
  await expect(rows.and(page.locator("[aria-selected=true]"))).toHaveCount(3);
  await page.keyboard.press("Meta+Backspace");
  await expect(
    page.getByText("Dateien hierher ziehen oder hochladen"),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Papierkorb", exact: true })
    .last()
    .click();
  await expect(
    page.getByRole("list", { name: "Papierkorb" }).getByRole("listitem"),
  ).toHaveCount(3);
});

test("shows the Drive as a grid, sorts it and inspects what is chosen", async ({
  page,
}) => {
  const entries = page
    .getByRole("listbox", { name: "Drive" })
    .getByRole("option");
  const inspector = page.getByRole("complementary", { name: "Informationen" });

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Belege");
  await page.keyboard.press("Enter");
  await filePicker(page).setInputFiles([
    { name: "klein.txt", mimeType: "text/plain", buffer: Buffer.from("a") },
    {
      name: "gross.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.alloc(5000),
    },
    { name: "mittel.csv", mimeType: "text/csv", buffer: Buffer.alloc(800) },
  ]);
  await expect(entries).toHaveText([
    /Belege/,
    /gross\.pdf/,
    /klein\.txt/,
    /mittel\.csv/,
  ]);
  await page.getByRole("button", { name: "Sortierung" }).click();
  await page.getByRole("option", { name: "Größe" }).click();
  await expect(entries).toHaveText([
    /Belege/,
    /klein\.txt/,
    /mittel\.csv/,
    /gross\.pdf/,
  ]);
  await page.getByRole("button", { name: "Aufsteigend" }).click();
  await expect(entries).toHaveText([
    /Belege/,
    /gross\.pdf/,
    /mittel\.csv/,
    /klein\.txt/,
  ]);
  await entries.filter({ hasText: "gross.pdf" }).click();
  await page.keyboard.press("Meta+I");
  await expect(inspector).toContainText("gross.pdf");
  await expect(inspector).toContainText("PDF");
  await expect(inspector).toContainText("Versionen1");
  await page.keyboard.press("ArrowDown");
  await expect(inspector).toContainText("mittel.csv");
  await page.keyboard.press("Shift+ArrowDown");
  await expect(inspector).toContainText("2 ausgewählt");
  await entries.filter({ hasText: "klein.txt" }).click();
  await page.keyboard.press("Enter");
  await page.getByRole("dialog").getByRole("textbox").fill("winzig.txt");
  await page.keyboard.press("Enter");
  await expect(entries.filter({ hasText: "winzig.txt" })).toBeVisible();
  await page.getByRole("button", { name: "Raster" }).click();
  await expect(page.locator(".drivegrid")).toBeVisible();
  await entries.filter({ hasText: "Belege" }).click();
  await page.keyboard.press("Meta+ArrowDown");
  await expect(page.locator(".drivecrumbs")).toContainText("Belege");
  await expect(page.getByText("Dieser Ordner ist leer")).toBeVisible();
  await page.keyboard.press("Meta+ArrowUp");
  await expect(entries).toHaveCount(4);
  await page.reload();
  await page.locator(".brand").waitFor();
  await page.keyboard.press("Meta+Shift+D");
  await expect(page.locator(".drivegrid")).toBeVisible();
  await expect(entries).toHaveText([
    /Belege/,
    /gross\.pdf/,
    /mittel\.csv/,
    /winzig\.txt/,
  ]);
});

test("shows transfers with their progress and pauses them", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const panel = page.locator(".drivetransfers");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Film.mp4", mimeType: "video/mp4", buffer: Buffer.alloc(100) },
  ]);
  await expect(rows).toHaveText([/Film\.mp4/]);
  const doc = await rows.first().getAttribute("data-id");

  await page.evaluate((doc) => {
    const notes = Object.values(
      JSON.parse(localStorage.getItem("kladde-test-notes") ?? "{}"),
    ) as { id: string; kind: string }[];
    const space = notes.find((note) => note.kind === "drive")?.id;
    const total = 2_000_000_000;
    const overview = {
      files: [{ space, doc, direction: "up", done: total / 4, total }],
      more: 0,
      done: total / 4,
      total,
      paused: false,
    };

    localStorage.setItem("kladde-test-transfers", JSON.stringify(overview));
    window.dispatchEvent(
      new CustomEvent("kladde-transfers", { detail: overview }),
    );
  }, doc);
  await expect(
    page.locator("aside").getByRole("img", { name: "25 % übertragen" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Übertragungen (1)" }).click();
  await expect(panel.getByRole("region", { name: "Hochladen" })).toContainText(
    "Film.mp4",
  );
  await expect(panel).toContainText("500 MB von 2 GB");
  await panel.getByRole("button", { name: "Alle pausieren" }).click();
  await expect(panel).toContainText("Übertragungen sind pausiert.");
  await panel.getByRole("button", { name: "Fortsetzen" }).click();
  await expect(
    panel.getByRole("button", { name: "Alle pausieren" }),
  ).toBeVisible();
});

test("duplicates, copies and moves items into other folders", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const home = page.locator(".drivecrumbs").getByRole("button", {
    name: "Drive",
  });
  const sheet = page.getByRole("dialog", { name: "Verschieben nach …" });

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Ziel");
  await page.keyboard.press("Enter");
  await filePicker(page).setInputFiles([
    { name: "Brief.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await expect(rows).toHaveText([/Ziel/, /Brief\.txt/]);
  await rows.filter({ hasText: "Brief.txt" }).click();
  await page.keyboard.press("Meta+D");
  await expect(rows).toHaveText([/Ziel/, /Brief Kopie\.txt/, /Brief\.txt/]);
  await page.keyboard.press("Meta+C");
  await rows.filter({ hasText: "Ziel" }).dblclick();
  await page.keyboard.press("Meta+V");
  await expect(rows).toHaveText([/Brief\.txt/]);
  await rows.first().dblclick();
  await expect(page.locator(".drivetext")).toHaveText("Hallo");
  await page.keyboard.press("Escape");
  await home.click();
  await rows.filter({ hasText: "Brief Kopie.txt" }).click({ button: "right" });
  await page.getByText("Verschieben nach …", { exact: true }).click();
  await sheet.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").last().getByRole("textbox").fill("Archiv");
  await page.keyboard.press("Enter");
  await expect(sheet.locator(".drivecrumbs")).toContainText("Archiv");
  await sheet.getByRole("button", { name: "Hierher verschieben" }).click();
  await expect(rows).toHaveText([/Archiv/, /Ziel/, /Brief\.txt/]);
  await rows.filter({ hasText: "Brief.txt" }).click();
  await page.keyboard.press("Meta+C");
  await rows.filter({ hasText: "Archiv" }).dblclick();
  await page.keyboard.press("Meta+Alt+KeyV");
  await expect(rows).toHaveText([/Brief Kopie\.txt/, /Brief\.txt/]);
  await home.click();
  await expect(rows).toHaveText([/Archiv/, /Ziel/]);
});

test("shows the Drive's storage and empties its trash from the settings", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const storage = page.locator(".drivestorage");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "alt.txt", mimeType: "text/plain", buffer: Buffer.alloc(2000) },
  ]);
  await rows.filter({ hasText: "alt.txt" }).click({ button: "right" });
  await page.getByText("In den Papierkorb", { exact: true }).click();
  await expect(
    page.getByText("Dateien hierher ziehen oder hochladen"),
  ).toBeVisible();
  await page.evaluate(() =>
    localStorage.setItem(
      "kladde-test-storage",
      JSON.stringify({
        stored: 3_200_000_000,
        waiting: 420_000_000,
        signed_in: true,
        server: {
          used: 12_400_000_000,
          quota: 50_000_000_000,
          drive: 9_800_000_000,
        },
      }),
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
  await expect(storage).toContainText("12,4 GB von 50 GB belegt");
  await expect(storage).toContainText("Noch nicht hochgeladen420 MB");
  await expect(storage).toContainText("Papierkorb2 kB");
  await storage.getByRole("button", { name: "Papierkorb leeren" }).click();
  await page
    .locator(".panel.ask")
    .getByRole("button", { name: "Papierkorb leeren" })
    .click();
  await expect(storage).toContainText("Papierkorb0 Byte");
  await expect(
    storage.getByRole("button", { name: "Papierkorb leeren" }),
  ).toBeHidden();
});
