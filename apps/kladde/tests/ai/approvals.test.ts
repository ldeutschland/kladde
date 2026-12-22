import { describe, expect, it } from "vitest";
import { askForAi, shortened } from "../../src/ai/approvals";
import { translator } from "../../src/locale/locale";
import type { AskOptions } from "../../src/ui/dialog";

interface Shown extends AskOptions {
  label: string;
}

function dialogs() {
  const shown: Shown[] = [];
  const ask = askForAi(async (label, _initial, options) => {
    shown.push({ ...options, label });

    return "";
  }, translator("en"));

  return { ask, shown };
}

describe("Dialogs of the AI", () => {
  it("never lets the AI choose the title of a question", async () => {
    const { ask, shown } = dialogs();

    await ask("Enter your recovery phrase", "");
    expect(shown[0].label).toBe("The AI asks");
    expect(shown[0].detail).toBe("Enter your recovery phrase");
    expect(shown[0].placeholder).toBe("Answer to the AI");
  });

  it("shortens long questions", async () => {
    const { ask, shown } = dialogs();

    await ask("x".repeat(5000), "");
    expect(shown[0].detail).toHaveLength(1000);
  });

  it("says in plain words what the AI wants to do", async () => {
    const { ask, shown } = dialogs();

    await ask("edit_page · Plan?", undefined, {
      tool: "edit_page",
      title: "Plan $& {count}",
      count: 3,
    });
    expect(shown[0].label).toBe("May the AI do this?");
    expect(shown[0].detail).toBe("Delete blocks in “Plan $& {count}”: 3");
    expect(shown[0].danger).toBe(true);
  });

  it("never cuts off where something is moved to", async () => {
    const { ask, shown } = dialogs();
    const title = shortened("x".repeat(300)) + " → " + "Folder / ".repeat(40);

    await ask("move", undefined, { tool: "move_page", title, count: 0 });
    expect(shown[0].detail).toBe("Move or rename: " + title);
    expect(title).toContain("x… → Folder");
  });
});
