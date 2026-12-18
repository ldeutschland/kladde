import { test, expect, type Page } from "@playwright/test";

test.beforeEach(async ({ page }, info) => {
  test.skip(info.project.name.includes("iphone"), "The Drive is on the Mac");
  await page.goto("/");
  await page.getByRole("button", { name: "Lokal starten" }).click();
});

function filePicker(page: Page) {
  return page.locator(".drivebar input[type=file]:not([webkitdirectory])");
}

async function addFiles(page: Page, names: string[]) {
  const rows = page.getByRole("listbox", { name: "Drive" }).getByRole("option");

  await page.keyboard.press("Meta+Shift+D");
  await filePicker(page).setInputFiles(
    names.map((name) => ({
      name,
      mimeType: "application/octet-stream",
      buffer: Buffer.alloc(10),
    })),
  );
  await expect(rows).toHaveCount(names.length);

  return Promise.all(
    names.map((name) =>
      rows.filter({ hasText: name }).first().getAttribute("data-id"),
    ),
  );
}

async function seedJobs(page: Page, jobs: object[], problem: string | null) {
  await page.evaluate(
    ({ jobs, problem }) => {
      const notes = Object.values(
        JSON.parse(localStorage.getItem("kladde-test-notes") ?? "{}"),
      ) as { id: string; kind: string }[];
      const space = notes.find((note) => note.kind === "drive")?.id;
      const overview = {
        files: [],
        more: 0,
        done: 0,
        total: 0,
        paused: false,
        problem,
      };

      localStorage.setItem(
        "kladde-test-transfer-jobs",
        JSON.stringify({
          jobs: jobs.map((job) => ({
            space,
            priority: 1,
            error: null,
            ...job,
          })),
          more: 0,
        }),
      );
      localStorage.setItem("kladde-test-transfers", JSON.stringify(overview));
      window.dispatchEvent(
        new CustomEvent("kladde-transfers", { detail: overview }),
      );
    },
    { jobs, problem },
  );
}

test("shows waiting, paused and failed files with their own controls", async ({
  page,
}) => {
  const [film, report, photo] = await addFiles(page, [
    "Film.mp4",
    "Bericht.pdf",
    "Foto.jpg",
  ]);
  const panel = page.locator(".drivetransfers");

  await seedJobs(
    page,
    [
      { doc: film, direction: "down", state: "queued", hold: "wifi" },
      { doc: report, direction: "down", state: "paused", hold: null },
      {
        doc: photo,
        direction: "up",
        state: "failed",
        hold: null,
        error: "Upload refused",
      },
    ],
    null,
  );
  await page.getByRole("button", { name: "Übertragungen (3)" }).click();

  const down = panel.getByRole("region", { name: "Herunterladen" });
  const failed = panel.getByRole("region", { name: "Fehlgeschlagen" });

  await expect(down.getByRole("listitem")).toHaveCount(2);
  await expect(down.locator("li", { hasText: "Film.mp4" })).toContainText(
    "Wartet auf WLAN",
  );
  await expect(down.locator("li", { hasText: "Bericht.pdf" })).toContainText(
    "Pausiert",
  );
  await expect(failed.locator("li", { hasText: "Foto.jpg" })).toContainText(
    "Übertragung fehlgeschlagen",
  );
  await expect(failed.getByRole("button", { name: "Abbrechen" })).toHaveCount(
    0,
  );

  await down
    .locator("li", { hasText: "Bericht.pdf" })
    .getByRole("button", { name: "Fortsetzen" })
    .click();
  await expect(down.locator("li", { hasText: "Bericht.pdf" })).toContainText(
    "Wartet",
  );
  await failed.getByRole("button", { name: "Wiederholen" }).click();
  await expect(panel.getByRole("region", { name: "Hochladen" })).toContainText(
    "Foto.jpg",
  );
  await down
    .locator("li", { hasText: "Film.mp4" })
    .getByRole("button", { name: "Abbrechen" })
    .click();
  await expect(down.getByRole("listitem")).toHaveCount(1);
});

test("tells when transfers wait for the network or for space", async ({
  page,
}) => {
  const [film] = await addFiles(page, ["Film.mp4"]);
  const panel = page.locator(".drivetransfers");

  await seedJobs(
    page,
    [{ doc: film, direction: "down", state: "queued", hold: "network" }],
    "network",
  );
  await page.getByRole("button", { name: "Übertragungen (1)" }).click();
  await expect(panel).toContainText("Wartet auf Netzwerk.");
  await expect(panel.locator("li", { hasText: "Film.mp4" })).toContainText(
    "Wartet auf Netzwerk",
  );

  await seedJobs(
    page,
    [{ doc: film, direction: "down", state: "queued", hold: "device" }],
    "device",
  );
  await expect(panel).toContainText("nicht genug Platz");
  await expect(panel.locator("li", { hasText: "Film.mp4" })).toContainText(
    "Speicher auf diesem Gerät voll",
  );
});

test("tells when prefetching waits for Low Power Mode to end", async ({
  page,
}) => {
  const [film] = await addFiles(page, ["Film.mp4"]);
  const panel = page.locator(".drivetransfers");

  await seedJobs(
    page,
    [
      {
        doc: film,
        direction: "down",
        state: "queued",
        priority: 2,
        hold: "power",
      },
    ],
    null,
  );
  await page.getByRole("button", { name: "Übertragungen (1)" }).click();
  await expect(panel.locator("li", { hasText: "Film.mp4" })).toContainText(
    "Wartet, bis der Stromsparmodus aus ist",
  );
});
