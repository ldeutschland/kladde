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
  const chosen = page.getByRole("toolbar", { name: "2 ausgewählt" });
  const search = page.getByRole("searchbox", { name: "In Drive suchen" });

  await expect(chosen).toBeVisible();
  await search.fill("Archiv");
  await expect(chosen).toBeHidden();
  await search.fill("");
  await expect(chosen).toBeVisible();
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
  const columns = page.getByRole("group", { name: "Sortieren nach" });

  await columns.getByRole("button", { name: "Größe" }).click();
  await expect(entries).toHaveText([
    /Belege/,
    /klein\.txt/,
    /mittel\.csv/,
    /gross\.pdf/,
  ]);
  await columns.getByRole("button", { name: "Größe" }).click();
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

test("groups a folder by kind and filters it in place", async ({ page }) => {
  const entries = page
    .getByRole("listbox", { name: "Drive" })
    .getByRole("option");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles(
    ["a.pdf", "b.jpg", "c.pdf"].map((name) => ({
      name,
      mimeType: "application/octet-stream",
      buffer: Buffer.alloc(10),
    })),
  );
  await expect(entries).toHaveCount(3);
  await page.getByRole("button", { name: /^Sortieren und gruppieren/ }).click();
  await page
    .getByRole("radiogroup", { name: "Gruppieren nach" })
    .getByRole("radio", { name: "Art" })
    .click();
  await page.keyboard.press("Escape");
  await expect(page.locator(".drivegrouphead")).toHaveText([
    /Bilder\s*1/,
    /PDFs\s*2/,
  ]);
  await expect(entries).toHaveText([/b\.jpg/, /a\.pdf/, /c\.pdf/]);
  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page
    .getByRole("group", { name: "Art" })
    .getByRole("button", { name: "PDFs" })
    .click();
  await expect(entries).toHaveText([/a\.pdf/, /c\.pdf/]);
  await expect(page.locator(".drivestatusbar")).toContainText(
    "2 von 3 Objekten",
  );
  await page.locator(".drivestatusbar").getByRole("button").click();
  await expect(entries).toHaveCount(3);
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

async function newFolder(page: Page, name: string) {
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill(name);
  await page.keyboard.press("Enter");
}

test("moves items one level up and into a folder found in the move sheet", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const toast = (text: string) =>
    page.locator(".toast").filter({ hasText: text });
  const sheet = page.getByRole("dialog", { name: "Verschieben nach …" });
  const targets = sheet.getByRole("tree", { name: "Ordner" });
  const moveHere = sheet.getByRole("button", { name: "Hierher verschieben" });

  await page.keyboard.press("Meta+Shift+D");
  await newFolder(page, "Archiv");
  await newFolder(page, "Fotos");
  await rows.filter({ hasText: "Archiv" }).dblclick();
  await newFolder(page, "2025");
  await rows.filter({ hasText: "2025" }).dblclick();
  await filePicker(page).setInputFiles([
    { name: "Brief.txt", mimeType: "text/plain", buffer: Buffer.from("a") },
  ]);
  await rows.filter({ hasText: "Brief.txt" }).click({ button: "right" });
  await page.getByText("Nach „Archiv“ verschieben", { exact: true }).click();
  await expect(toast("1 nach „Archiv“ verschoben")).toBeVisible();
  await expect(page.getByText("Dieser Ordner ist leer")).toBeVisible();
  await page.keyboard.press("Meta+[");
  await expect(rows).toHaveText([/2025/, /Brief\.txt/]);
  await rows.filter({ hasText: "Brief.txt" }).click({ button: "right" });
  await page.getByText("Verschieben nach …", { exact: true }).click();
  await expect(targets.getByRole("treeitem", { selected: true })).toHaveText(
    /Archiv.*Aktueller Ort/,
  );
  await expect(moveHere).toBeDisabled();
  await sheet.getByRole("searchbox", { name: "Ordner suchen" }).fill("fot");
  await expect(targets.getByRole("treeitem")).toHaveText([/Fotos/]);
  await targets.getByRole("treeitem").click();
  await moveHere.click();
  await expect(toast("1 nach „Fotos“ verschoben")).toBeVisible();
  await expect(rows).toHaveText([/2025/]);
  await page.keyboard.press("Meta+[");
  await rows.filter({ hasText: "Archiv" }).click({ button: "right" });
  await page.getByText("Verschieben nach …", { exact: true }).click();
  await expect(
    targets.getByRole("treeitem").filter({ hasText: "Archiv" }),
  ).toHaveAttribute("aria-disabled", "true");
  await page.keyboard.press("Escape");
  await rows.filter({ hasText: "Fotos" }).dblclick();
  await expect(rows).toHaveText([/Brief\.txt/]);
});

test("drops list columns as the Drive window narrows", async ({ page }) => {
  const columns = page.getByRole("group", { name: "Sortieren nach" });
  const row = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const recent = page.getByRole("list", { name: "Zuletzt" });
  const sidebar = page.getByRole("navigation", { name: "Ordnerleiste" });
  const shownAt = async (width: number, shown: string[]) => {
    await page.setViewportSize({ width, height: 800 });
    for (const column of ["Art", "Geändert", "Größe"])
      await expect(columns.getByRole("button", { name: column })).toBeVisible({
        visible: shown.includes(column),
      });
  };

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Brief.txt", mimeType: "text/plain", buffer: Buffer.from("a") },
  ]);
  await expect(row).toHaveCount(1);
  await shownAt(1200, ["Art", "Geändert", "Größe"]);
  await shownAt(1100, ["Art", "Geändert"]);
  await expect(row.locator('[data-column="size"]')).toBeHidden();
  await shownAt(1000, ["Geändert"]);
  await shownAt(900, []);
  await expect(row.locator('[data-column="modified"]')).toBeHidden();
  await expect(sidebar).toBeVisible();
  await shownAt(820, ["Geändert"]);
  await expect(sidebar).toBeHidden();
  await page.setViewportSize({ width: 1200, height: 800 });
  await page
    .getByRole("button", { name: "Zuletzt", exact: true })
    .last()
    .click();
  const cells = recent.getByRole("listitem").first().locator("[data-column]");

  await expect(cells).toHaveCount(2);
  await expect(cells.first()).toBeVisible();
  await page.setViewportSize({ width: 900, height: 800 });
  await expect(cells.first()).toBeHidden();
  await expect(cells.last()).toBeVisible();
  await page.setViewportSize({ width: 700, height: 800 });
  await expect(cells.last()).toBeHidden();
  await expect(recent).toContainText("Brief.txt");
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

test("uploads into a folder and exports it from its menu", async ({ page }) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Belege");
  await page.keyboard.press("Enter");
  await rows.filter({ hasText: "Belege" }).click({ button: "right" });
  const chooser = page.waitForEvent("filechooser");

  await page.getByText("Hierher hochladen …", { exact: true }).click();
  await (
    await chooser
  ).setFiles([
    { name: "Quittung.txt", mimeType: "text/plain", buffer: Buffer.from("1") },
  ]);
  await rows.filter({ hasText: "Belege" }).dblclick();
  await expect(rows).toHaveText([/Quittung\.txt/]);
  await page.keyboard.press("Meta+ArrowUp");
  await rows.filter({ hasText: "Belege" }).click({ button: "right" });
  await page.getByText("Exportieren …", { exact: true }).click();
  await expect
    .poll(() =>
      page.evaluate(() => localStorage.getItem("kladde-test-export") ?? ""),
    )
    .toContain("Quittung.txt");
  const exported = await page.evaluate(() =>
    JSON.parse(localStorage.getItem("kladde-test-export") ?? "{}"),
  );

  expect(exported.name).toBe("Belege");
  expect(exported.entries).toEqual([
    {
      folders: [],
      file: expect.objectContaining({ name: "Quittung.txt" }),
    },
  ]);
});

test("lists recent files across folders and keeps both on a name clash", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const recent = page.getByRole("list", { name: "Zuletzt" });

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Tief");
  await page.keyboard.press("Enter");
  await rows.filter({ hasText: "Tief" }).dblclick();
  await filePicker(page).setInputFiles([
    { name: "innen.txt", mimeType: "text/plain", buffer: Buffer.from("tief") },
  ]);
  await page.keyboard.press("Meta+ArrowUp");
  await filePicker(page).setInputFiles([
    { name: "innen.txt", mimeType: "text/plain", buffer: Buffer.from("oben") },
  ]);
  await page.getByRole("button", { name: "Zuletzt" }).click();
  await expect(recent.getByRole("listitem")).toHaveCount(2);
  await expect(recent.getByRole("listitem").last()).toContainText(
    "Drive / Tief",
  );
  await recent
    .getByRole("listitem")
    .first()
    .getByRole("button", { name: "innen.txt", exact: true })
    .click();
  await expect(page.locator(".drivetext")).toHaveText("oben");
  await page.keyboard.press("Escape");
  await recent
    .getByRole("button", { name: "Im Ordner zeigen: innen.txt" })
    .last()
    .click();
  await expect(page.locator(".drivecrumbs")).toContainText("Tief");
  await page.keyboard.press("Meta+ArrowUp");
  await rows
    .filter({ hasText: "innen.txt" })
    .dragTo(rows.filter({ hasText: "Tief" }));
  await rows.filter({ hasText: "Tief" }).dblclick();
  await expect(rows).toHaveText([/innen 2\.txt/, /innen\.txt/]);
});

test("asks before syncing the Drive and marks each file's state", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Bild.txt", mimeType: "text/plain", buffer: Buffer.alloc(1500) },
  ]);
  await expect(rows).toHaveText([/Bild\.txt/]);
  const doc = await rows.first().getAttribute("data-id");

  await page.evaluate((doc) => {
    const notes = Object.values(
      JSON.parse(localStorage.getItem("kladde-test-notes") ?? "{}"),
    ) as { id: string; kind: string }[];
    const drive = notes.find((note) => note.kind === "drive")?.id;

    localStorage.setItem("kladde-test-sync", "{}");
    localStorage.setItem(
      "kladde-test-sync-books",
      JSON.stringify({ excluded: [drive] }),
    );
    localStorage.setItem(
      "kladde-test-file-states",
      JSON.stringify({ [doc ?? ""]: "waiting" }),
    );
  }, doc);
  await page.reload();
  await page.locator(".brand").waitFor();
  await page.keyboard.press("Meta+Shift+D");
  await expect(rows.first().getByRole("img")).toHaveAccessibleName(
    "Wartet auf den Upload",
  );
  await page
    .locator(".drivebar")
    .getByRole("button", { name: "Synchronisieren" })
    .click();
  const ask = page.locator(".panel.ask");

  await expect(ask).toContainText("Drive synchronisieren?");
  await expect(ask).toContainText("2 kB werden Ende-zu-Ende-verschlüsselt");
  await ask.getByRole("button", { name: "Synchronisieren" }).click();
  await expect(page.locator(".drivebar .drivesync")).toHaveAttribute(
    "title",
    /.+/,
  );
  await expect(
    page.locator(".drivebar").getByRole("button", { name: "Synchronisieren" }),
  ).toBeHidden();
  await page.evaluate((doc) => {
    const notes = Object.values(
      JSON.parse(localStorage.getItem("kladde-test-notes") ?? "{}"),
    ) as { id: string; kind: string }[];
    const space = notes.find((note) => note.kind === "drive")?.id;
    const overview = {
      files: [{ space, doc, direction: "up", done: 500, total: 1500 }],
      more: 0,
      done: 500,
      total: 1500,
      paused: false,
    };

    window.dispatchEvent(
      new CustomEvent("kladde-transfers", { detail: overview }),
    );
  }, doc);
  await expect(rows.first().getByRole("img")).toHaveAccessibleName(
    "Wird hochgeladen",
  );
});

test("jumps by typing and selects tiles with a drawn box", async ({ page }) => {
  const entries = page
    .getByRole("listbox", { name: "Drive" })
    .getByRole("option");
  const chosen = entries.and(page.locator("[aria-selected=true]"));

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles(
    ["Apfel", "Birne", "Kirsche", "Kiwi", "Zitrone"].map((name) => ({
      name: name + ".txt",
      mimeType: "text/plain",
      buffer: Buffer.from(name),
    })),
  );
  await expect(entries).toHaveCount(5);
  await entries.first().click();
  await page.keyboard.type("kiw");
  await expect(chosen).toHaveText([/Kiwi\.txt/]);
  await page.getByRole("button", { name: "Ordnerleiste" }).click();
  await page.getByRole("button", { name: "Raster" }).click();
  const grid = page.locator(".drivegrid");
  const box = (await grid.boundingBox())!;
  const second = (await entries.nth(1).boundingBox())!;

  await page.mouse.move(box.x + 2, box.y + box.height + 40);
  await page.mouse.down();
  await page.mouse.move(second.x + 20, second.y + 20, { steps: 4 });
  await expect(page.locator(".drivemarquee")).toBeVisible();
  await page.mouse.up();
  await expect(chosen).toHaveText([/Apfel\.txt/, /Birne\.txt/]);
  await expect(page.locator(".drivemarquee")).toBeHidden();
});

test("tells about failed uploads, retries them and waits offline", async ({
  page,
  context,
}) => {
  const panel = page.locator(".drivetransfers");

  await page.keyboard.press("Meta+Shift+D");
  await page.evaluate(() => {
    const overview = {
      files: [],
      more: 0,
      done: 0,
      total: 0,
      problem: "files",
    };

    localStorage.setItem("kladde-test-transfers", JSON.stringify(overview));
    window.dispatchEvent(
      new CustomEvent("kladde-transfers", { detail: overview }),
    );
  });
  await expect(page.locator(".drivebadge[data-problem]")).toHaveText("!");
  await page.getByRole("button", { name: "Übertragungen" }).click();
  await expect(panel).toContainText(
    "Einige Dateien ließen sich nicht hochladen",
  );
  await panel.getByRole("button", { name: "Jetzt erneut versuchen" }).click();
  await expect(panel).toContainText("Gerade wird nichts übertragen.");
  await expect(panel).not.toContainText("nicht hochladen");
  await context.setOffline(true);
  await expect(panel).toContainText("Wartet auf Netzwerk");
  await context.setOffline(false);
  await expect(panel).not.toContainText("Wartet auf Netzwerk");
});

test("turns the Drive off on this device only once it syncs", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const openSettings = async () => {
    await page
      .locator("aside")
      .getByRole("button", { name: "Einstellungen", exact: true })
      .click();
    await page
      .locator(".settingspanel")
      .getByRole("button", { name: "Drive", exact: true })
      .click();
  };
  const turnOff = async () => {
    await page.getByRole("button", { name: "Drive auf diesem Gerät" }).click();
    await page
      .locator(".panel.ask")
      .getByRole("button", { name: "Ausschalten" })
      .click();
  };

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "wichtig.txt", mimeType: "text/plain", buffer: Buffer.from("!") },
  ]);
  await expect(rows).toHaveText([/wichtig\.txt/]);
  await openSettings();
  await turnOff();
  await expect(page.getByRole("alert")).toContainText(
    "erst ausschalten, wenn sie synchronisiert ist",
  );
  await page.evaluate(() => localStorage.setItem("kladde-test-sync", "{}"));
  await page.reload();
  await page.locator(".brand").waitFor();
  await openSettings();
  await turnOff();
  await page.locator(".brand").waitFor();
  await page.keyboard.press("Meta+Shift+D");
  await expect(
    page.getByText("Die Drive ist auf diesem Gerät ausgeschaltet."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Drive einschalten" }).click();
  await page.locator(".brand").waitFor();
  await page.keyboard.press("Meta+Shift+D");
  await expect(
    page.getByText("Dateien hierher ziehen oder hochladen"),
  ).toBeVisible();
});

async function recognize(page: Page, texts: Record<string, unknown>) {
  await page.evaluate((known) => {
    const notes = JSON.parse(localStorage.getItem("kladde-test-notes") ?? "{}");
    const byTitle = Object.fromEntries(
      Object.values(notes as Record<string, { id: string; title: string }>).map(
        (note) => [note.title, note.id],
      ),
    );
    const stored = Object.fromEntries(
      Object.entries(known).map(([title, text]) => [byTitle[title], text]),
    );

    localStorage.setItem("kladde-test-drive-texts", JSON.stringify(stored));
  }, texts);
}

test("finds files by name, recognized text and labels and narrows them with chips", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const found = page
    .getByRole("list", { name: "Suchergebnisse" })
    .getByRole("listitem");
  const search = page.getByRole("searchbox", { name: "In Drive suchen" });
  const inspector = page.getByRole("complementary", { name: "Informationen" });

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Urlaub");
  await page.keyboard.press("Enter");
  await rows.filter({ hasText: "Urlaub" }).dblclick();
  await filePicker(page).setInputFiles([
    { name: "IMG_0042.jpg", mimeType: "image/jpeg", buffer: Buffer.alloc(900) },
  ]);
  await page.keyboard.press("Meta+ArrowUp");
  await filePicker(page).setInputFiles([
    {
      name: "Scan 12.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.alloc(2000),
    },
    { name: "Notiz.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await expect(rows).toHaveText([/Urlaub/, /Notiz\.txt/, /Scan 12\.pdf/]);
  await recognize(page, {
    "Scan 12.pdf": {
      status: "ready",
      text: "Rechnung der Stadtwerke über 128,40 Euro",
    },
    "IMG_0042.jpg": { status: "unsupported", labels: ["Strand", "Meer"] },
  });

  await rows.filter({ hasText: "Notiz.txt" }).click();
  await page.keyboard.press("Meta+F");
  await expect(search).toBeFocused();
  await search.fill("stadtwerke");
  await expect(found).toHaveCount(1);
  await expect(found.first()).toContainText("Scan 12.pdf");
  await expect(found.first().locator("mark")).toHaveText("Stadtwerke");
  await search.fill("strand");
  await expect(found).toHaveCount(1);
  await expect(found.first()).toContainText("IMG_0042.jpg");
  await expect(found.first()).toContainText("Erkannt: Strand");
  await expect(found.first()).toContainText("Drive / Urlaub");
  await search.press("Escape");
  await expect(rows).toHaveCount(3);

  await page.getByRole("button", { name: "Filter", exact: true }).click();
  await page.getByRole("button", { name: "PDFs", exact: true }).click();
  await expect(rows).toHaveText([/Scan 12\.pdf/]);
  await page.getByRole("button", { name: "Bilder", exact: true }).click();
  await expect(rows).toHaveText([/Scan 12\.pdf/]);
  await page.getByRole("button", { name: "Ganze Drive" }).click();
  await expect(found).toHaveCount(2);
  await page.getByRole("button", { name: "PDFs", exact: true }).click();
  await expect(found).toHaveText([/IMG_0042\.jpg/]);
  await search.fill("nirgends");
  await expect(page.getByText("Keine Treffer")).toBeVisible();
  await page.getByRole("button", { name: "Filter zurücksetzen" }).click();
  await expect(search).toHaveValue("");
  await expect(rows).toHaveCount(3);

  await rows.filter({ hasText: "Urlaub" }).dblclick();
  await rows.filter({ hasText: "IMG_0042.jpg" }).click();
  await page.keyboard.press("Meta+I");
  await expect(inspector).toContainText("Kein Text");
  await expect(inspector).toContainText("Strand, Meer");
});

test("updates the recognized text of a chosen file while it is shown", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const inspector = page.getByRole("complementary", { name: "Informationen" });

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles([
    { name: "Scan.pdf", mimeType: "application/pdf", buffer: Buffer.alloc(90) },
  ]);
  await expect(rows).toHaveCount(1);
  await recognize(page, { "Scan.pdf": { status: "unsupported" } });
  await rows.click();
  await page.keyboard.press("Meta+I");
  await expect(inspector).toContainText("Kein Text");

  await recognize(page, { "Scan.pdf": { status: "ready", text: "Rechnung" } });
  await rows.click();
  await page.keyboard.press("Enter");
  await page.getByRole("dialog").getByRole("textbox").fill("Beleg.pdf");
  await page.keyboard.press("Enter");
  await expect(rows).toHaveText(/Beleg\.pdf/);
  await expect(inspector).toContainText("Text erkannt");
});

test("shows Drive files as their own group in the search palette", async ({
  page,
}) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const palette = page.getByRole("dialog", { name: "Suche" });

  await page.keyboard.press("Meta+Shift+D");
  await page.getByRole("button", { name: "Neuer Ordner" }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Verträge");
  await page.keyboard.press("Enter");
  await rows.filter({ hasText: "Verträge" }).dblclick();
  await filePicker(page).setInputFiles([
    {
      name: "Miete.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("Kaution drei Monatsmieten"),
    },
  ]);
  await expect(rows).toHaveText([/Miete\.txt/]);
  await recognize(page, {
    "Miete.txt": { status: "ready", text: "Kaution drei Monatsmieten" },
  });
  await page.keyboard.press("Meta+ArrowUp");

  await page.keyboard.press("Meta+K");
  await palette.getByRole("textbox", { name: "Suche" }).fill("kaution");
  await expect(palette.getByRole("heading", { name: "Drive" })).toBeVisible();
  const hit = palette.getByRole("button", { name: /Miete\.txt/ });

  await expect(hit).toContainText("Drive / Verträge");
  await expect(hit.locator("mark")).toHaveText("Kaution");
  await hit.click();
  await expect(palette).toBeHidden();
  await expect(page.locator(".drivecrumbs")).toContainText("Verträge");
  await expect(page.locator(".drivetext")).toHaveText(
    "Kaution drei Monatsmieten",
  );
});

async function searchReports(page: Page) {
  const found = page
    .getByRole("list", { name: "Suchergebnisse" })
    .getByRole("listitem");

  await page.keyboard.press("Meta+Shift+D");
  await newFolder(page, "Ablage");
  await page
    .getByRole("listbox", { name: "Drive" })
    .getByRole("option")
    .filter({ hasText: "Ablage" })
    .dblclick();
  await filePicker(page).setInputFiles(
    ["Bericht Mai.txt", "Bericht Juni.txt"].map((name) => ({
      name,
      mimeType: "text/plain",
      buffer: Buffer.from(name),
    })),
  );
  await page.keyboard.press("Meta+ArrowUp");
  await page.getByRole("searchbox", { name: "In Drive suchen" }).fill("beric");
  await expect(found).toHaveCount(2);

  return found;
}

test("keeps search results in step with renamed and deleted files", async ({
  page,
}) => {
  const found = await searchReports(page);

  await found.filter({ hasText: "Mai" }).click({ button: "right" });
  await page.getByText("Umbenennen", { exact: true }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Bericht April.txt");
  await page.keyboard.press("Enter");
  await expect(found.filter({ hasText: "Mai" })).toHaveCount(0);
  await expect(found.filter({ hasText: "April" })).toHaveCount(1);
  await found.filter({ hasText: "Juni" }).click({ button: "right" });
  await page.getByText("In den Papierkorb", { exact: true }).click();
  await expect(found).toHaveCount(1);
  await expect(found).toContainText("April");
});

test("duplicates a search result in the folder it is in", async ({ page }) => {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");
  const found = await searchReports(page);

  await found.filter({ hasText: "Mai" }).click({ button: "right" });
  await page.getByText("Duplizieren", { exact: true }).click();
  await page
    .getByRole("searchbox", { name: "In Drive suchen" })
    .press("Escape");
  await expect(rows).toHaveText([/Ablage/]);
  await rows.first().dblclick();
  await expect(rows).toHaveText([
    /Bericht Juni\.txt/,
    /Bericht Mai Kopie\.txt/,
    /Bericht Mai\.txt/,
  ]);
});
