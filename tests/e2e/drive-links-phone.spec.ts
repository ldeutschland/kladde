import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(!info.project.name.includes("iphone"), "Pasting on the phone");
  await page.goto("/?iphone");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function copyLinkOfNewFile(page: Page) {
  await page.locator("nav.bottom").getByRole("button", { name: "Drive" }).tap();
  const chooser = page.waitForEvent("filechooser");

  await page.locator(".bottomadd").tap();
  await page.getByRole("menuitem", { name: "Dateien" }).tap();
  await (
    await chooser
  ).setFiles([
    { name: "Plan.txt", mimeType: "text/plain", buffer: Buffer.from("Hallo") },
  ]);
  await expect(rows(page)).toHaveText([/Plan\.txt/]);
  await page.evaluate(() => {
    const clipboard = navigator.clipboard as unknown as {
      write: (items: ClipboardItem[]) => Promise<void>;
    };

    clipboard.write = async (items) => {
      const html = await items[0].getType("text/html");

      (window as unknown as { copied: string }).copied = await html.text();
    };
  });
  await rows(page).first().click({ button: "right" });
  await page.getByRole("menuitem", { name: "Link kopieren" }).tap();
  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { copied?: string }).copied),
    )
    .toContain("Plan.txt");
}

test("pastes a Drive link into a page and opens the file", async ({ page }) => {
  await copyLinkOfNewFile(page);
  await page.locator("nav.bottom").getByRole("button", { name: "Start" }).tap();
  await page.getByRole("button", { name: "Neue Seite" }).first().tap();
  await page.locator(".bn-editor[contenteditable=true]").tap();
  await page.evaluate(() => {
    const transfer = new DataTransfer();

    transfer.setData(
      "text/html",
      (window as unknown as { copied: string }).copied,
    );
    document.querySelector(".bn-editor")!.dispatchEvent(
      new ClipboardEvent("paste", {
        bubbles: true,
        cancelable: true,
        clipboardData: transfer,
      }),
    );
  });

  const chip = page.locator(".pagelink[data-kind=file]");

  await expect(chip).toContainText("Plan.txt");
  await expect(chip.locator(".pagelinksize")).toHaveText("5 Byte");
  await chip.tap();
  await expect(page.locator(".drivetext")).toHaveText("Hallo");
});
