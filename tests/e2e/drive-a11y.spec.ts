import { test, expect, type Page } from "@playwright/test";

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function start(page: Page, phone: boolean) {
  await page.goto(phone ? "/?iphone" : "/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
}

async function uploadOnMac(page: Page, names: string[]) {
  await page.keyboard.press("Meta+Shift+D");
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

test.describe("on the Mac", () => {
  test.beforeEach(async ({ page }, info) => {
    test.skip(info.project.name.includes("iphone"), "Keyboard on the Mac");
    await start(page, false);
  });

  test("moves through the Drive with the keyboard alone", async ({ page }) => {
    await uploadOnMac(page, ["a.txt", "b.txt", "c.txt"]);
    const stops = rows(page).and(page.locator('[tabindex="0"]'));

    await expect(stops).toHaveCount(1);
    await expect(rows(page).first()).toHaveAttribute("aria-setsize", "3");
    await expect(rows(page).nth(2)).toHaveAttribute("aria-posinset", "3");

    await rows(page).first().focus();
    await page.keyboard.press("ArrowDown");
    await expect(rows(page).nth(1)).toBeFocused();
    await expect(stops).toHaveText([/b\.txt/]);

    await page.keyboard.press("Shift+F10");
    const menu = page.getByRole("menu");

    await expect(menu).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(menu).toHaveAttribute("aria-activedescendant", /.+/);
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(rows(page).nth(1)).toBeFocused();

    await page.keyboard.press("Shift+F10");
    await expect(menu).toBeFocused();
    for (let step = 0; step < 4; step++) await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    await expect(
      page.getByRole("dialog", { name: "Versionen von „b.txt“" }),
    ).toBeVisible();
  });

  test("names tiles with their sync state", async ({ page }) => {
    await uploadOnMac(page, ["a.txt"]);
    const doc = await rows(page).first().getAttribute("data-id");

    await page.evaluate(
      (doc) =>
        localStorage.setItem(
          "kladde-test-file-states",
          JSON.stringify({ [doc!]: "synced" }),
        ),
      doc,
    );
    await page.getByRole("button", { name: "Raster" }).click();
    await page.reload();
    await page.locator(".brand").waitFor();
    await page.keyboard.press("Meta+Shift+D");
    await expect(rows(page).first()).toHaveAttribute(
      "aria-label",
      "a.txt, Auf diesem Gerät und auf dem Server",
    );
  });
});

test.describe("on the iPhone", () => {
  test.beforeEach(async ({ page }, info) => {
    test.skip(!info.project.name.includes("iphone"), "Phone layout");
    await start(page, true);
    await page
      .locator("nav.bottom")
      .getByRole("button", { name: "Drive" })
      .tap();
  });

  test("moves between segments with arrow keys", async ({ page }) => {
    const all = page.getByRole("radio", { name: "Alle" });

    await expect(all).toHaveAttribute("tabindex", "0");
    await all.focus();
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("radio", { name: "Zuletzt" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  test("adds files from Recent into the Drive itself", async ({ page }) => {
    await page.getByRole("radio", { name: "Zuletzt" }).tap();
    await page.locator(".bottomadd").tap();
    await expect(
      page.getByRole("menuitem", { name: "Neue Seite" }),
    ).toHaveCount(0);
    const chooser = page.waitForEvent("filechooser");

    await page.getByRole("menuitem", { name: "Dateien" }).tap();
    await (
      await chooser
    ).setFiles([
      { name: "Plan.txt", mimeType: "text/plain", buffer: Buffer.from("x") },
    ]);
    await page.getByRole("radio", { name: "Alle" }).tap();
    await expect(rows(page)).toHaveText([/Plan\.txt/]);
  });

  test("keeps closed swipe actions out of reach", async ({ page }) => {
    const chooser = page.waitForEvent("filechooser");

    await page.locator(".bottomadd").tap();
    await page.getByRole("menuitem", { name: "Dateien" }).tap();
    await (
      await chooser
    ).setFiles([
      { name: "Plan.txt", mimeType: "text/plain", buffer: Buffer.from("x") },
    ]);
    await expect(rows(page)).toHaveCount(1);
    await expect(page.locator(".driveswipetrailing")).toHaveAttribute(
      "inert",
      "",
    );
    await expect(page.getByRole("button", { name: "Löschen" })).toHaveCount(0);
  });
});
