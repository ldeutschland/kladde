import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "Dragging is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
  await page.locator(".brand").waitFor();
});

function rows(page: Page) {
  return page.getByRole("listbox", { name: "Drive" }).getByRole("option");
}

async function uploadPlan(page: Page) {
  await page.keyboard.press("Meta+Shift+D");
  await page
    .locator(".drivebar input[type=file]:not([webkitdirectory])")
    .setInputFiles([
      {
        name: "Plan.txt",
        mimeType: "text/plain",
        buffer: Buffer.from("Inhalt"),
      },
    ]);
  await expect(rows(page).filter({ hasText: "Plan.txt" })).toBeVisible();
}

async function newPage(page: Page, title: string) {
  await page.locator("aside").getByRole("button", { name: "Start" }).click();
  await page
    .locator(".quick")
    .getByRole("button", { name: "Neue Seite" })
    .click();
  await page.getByRole("textbox", { name: "Titel", exact: true }).fill(title);
  await page.locator(".bn-editor[contenteditable=true]").click();
  await page.keyboard.type("Siehe ");
}

async function dragPlanThroughTab(page: Page, title: string, copy: boolean) {
  await page.evaluate(
    ({ title, copy }) => {
      const transfer = new DataTransfer();
      const row = [...document.querySelectorAll("[role=option]")].find((r) =>
        r.textContent?.includes("Plan.txt"),
      )!;
      const tab = [...document.querySelectorAll(".apptab")].find((t) =>
        t.textContent?.includes(title),
      )!;
      const fire = (target: Element, type: string) =>
        target.dispatchEvent(
          new DragEvent(type, {
            bubbles: true,
            cancelable: true,
            dataTransfer: transfer,
            altKey: copy,
          }),
        );

      fire(row, "dragstart");
      fire(tab, "dragenter");
      (window as unknown as { dragged: DataTransfer }).dragged = transfer;
    },
    { title, copy },
  );
  await expect(page.locator(".bn-editor[contenteditable=true]")).toBeVisible();
  await page.evaluate((copy) => {
    const transfer = (window as unknown as { dragged: DataTransfer }).dragged;
    const editor = document.querySelector(".bn-editor")!;

    for (const type of ["dragover", "drop"])
      editor.dispatchEvent(
        new DragEvent(type, {
          bubbles: true,
          cancelable: true,
          dataTransfer: transfer,
          altKey: copy,
        }),
      );
  }, copy);
}

async function driveInNewTab(page: Page) {
  await page.keyboard.press("Meta+t");
  await page.keyboard.press("Meta+Shift+D");
  await expect(rows(page).filter({ hasText: "Plan.txt" })).toBeVisible();
}

test("links a Drive file into a page through its tab and opens it", async ({
  page,
}) => {
  const chip = page.locator(".pagelink[data-kind=file]");

  await uploadPlan(page);
  await newPage(page, "Notizen");
  await driveInNewTab(page);
  await dragPlanThroughTab(page, "Notizen", false);

  await expect(chip).toContainText("Plan.txt");
  await expect(chip.locator(".pagelinksize")).toHaveText("6 Byte");
  await expect(page.locator("header.top").getByRole("status")).toHaveText(
    "Gespeichert",
  );

  await chip.click();
  await expect(page.locator(".drivetext")).toHaveText("Inhalt");
  await page.keyboard.press("Escape");
  await rows(page).filter({ hasText: "Plan.txt" }).click();
  await page.keyboard.press("Meta+I");
  await expect(page.getByRole("region", { name: "Verlinkt in" })).toContainText(
    "Notizen",
  );
});

test("inserts a Drive file as a copy with the option key", async ({ page }) => {
  await uploadPlan(page);
  await newPage(page, "Kopien");
  await driveInNewTab(page);
  await dragPlanThroughTab(page, "Kopien", true);

  await expect(page.locator(".bn-editor")).toContainText("Plan.txt");
  await expect(page.locator(".pagelink[data-kind=file]")).toHaveCount(0);
  await expect(page.locator("[data-content-type=file]")).toHaveCount(1);
});

test("a copy of a renamed Drive file carries the new name", async ({
  page,
}) => {
  await uploadPlan(page);
  await rows(page).filter({ hasText: "Plan.txt" }).click({ button: "right" });
  await page.getByText("Umbenennen", { exact: true }).click();
  await page.getByRole("dialog").getByRole("textbox").fill("Neuer Plan.txt");
  await page.keyboard.press("Enter");
  await expect(rows(page)).toHaveText([/Neuer Plan\.txt/]);
  await newPage(page, "Umbenannt");
  await driveInNewTab(page);
  await dragPlanThroughTab(page, "Umbenannt", true);

  await expect(page.locator("[data-content-type=file]")).toContainText(
    "Neuer Plan.txt",
  );
});

test("copies a link to a Drive file from its menu", async ({ page }) => {
  await uploadPlan(page);
  await page.evaluate(() => {
    const clipboard = navigator.clipboard as unknown as {
      write: (items: ClipboardItem[]) => Promise<void>;
    };

    clipboard.write = async (items) => {
      const html = await items[0].getType("text/html");

      (window as unknown as { copied: string }).copied = await html.text();
    };
  });
  await rows(page).filter({ hasText: "Plan.txt" }).click({ button: "right" });
  await page.getByText("Link kopieren", { exact: true }).click();

  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { copied?: string }).copied),
    )
    .toMatch(/^<a href="kladde:[0-9a-f-]{36}">Plan\.txt<\/a>$/);
});
