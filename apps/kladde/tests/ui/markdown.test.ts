import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Markdown } from "../../src/ui/Markdown";

function html(text: string) {
  return renderToStaticMarkup(createElement(Markdown, { text }));
}

describe("Text of an AI answer", () => {
  it("shows a long line of brackets without freezing", () => {
    const hostile = ["[".repeat(150_000), "[a](b".repeat(30_000)];

    for (const line of hostile) {
      const started = performance.now();

      expect(html(line)).toContain(line);
      expect(performance.now() - started).toBeLessThan(2000);
    }
  });

  it("keeps the numbers of a list that is interrupted", () => {
    const shown = html("1. Eins\n   Mehr dazu\n2. Zwei\n3. Drei");

    expect(shown).toContain('<ol start="1"><li>Eins</li></ol>');
    expect(shown).toContain('<ol start="2"><li>Zwei</li><li>Drei</li></ol>');
  });

  it("keeps underscores and stars inside words and calculations", () => {
    expect(html("user_first_name und 2*3*4")).toContain(
      "user_first_name und 2*3*4",
    );
  });

  it("still shows emphasis next to spaces and punctuation", () => {
    const shown = html("(_leise_), *wichtig*! **fett** und **_beides_**");

    expect(shown).toContain("(<em>leise</em>), <em>wichtig</em>!");
    expect(shown).toContain("<strong>fett</strong>");
    expect(shown).toContain("<strong><em>beides</em></strong>");
  });
});
