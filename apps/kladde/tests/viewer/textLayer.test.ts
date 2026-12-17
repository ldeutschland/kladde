import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import type { ReactElement } from "react";
import { TextLayer } from "../../src/viewer/TextLayer";
import {
  apply,
  turnedSize,
  type Matrix,
  type Turn,
} from "../../src/viewer/marks";
import type { PageLine, PageText } from "../../src/viewer/pageText";

interface Styled {
  style: {
    left?: number;
    top?: number;
    fontSize?: number;
    width?: number;
    height?: number;
    transform: string;
  };
  children: unknown;
}

type Layer = ReactElement<Styled>;
type Line = ReactElement<object, (props: object) => Layer>;

const WIDTH = 800;
const HEIGHT = 600;
const SCALE = 2;
const CHAR_WIDTH = 50;
const MEASURE_SIZE = 100;
const TURNS: Turn[] = [0, 90, 180, 270];
const LINE: PageLine = { t: "Hallo", b: [0.1, 0.25, 0.5, 0.02] };

function layer(rotation: Turn, turn: Turn = 0) {
  return TextLayer({
    text: { rotation, lines: [LINE] } satisfies PageText,
    width: WIDTH,
    height: HEIGHT,
    turn,
    scale: SCALE,
  }) as Layer;
}

function matrixOf(element: Layer) {
  return (element.props.style.transform.match(/-?\d+(?:\.\d+)?/g) ?? []).map(
    Number,
  ) as Matrix;
}

function coveredBox(element: Layer) {
  const { width = 0, height = 0 } = element.props.style;
  const matrix = matrixOf(element);
  const corners = [
    [0, 0],
    [width, 0],
    [0, height],
    [width, height],
  ].map(([x, y]) => apply(matrix, [x, y]));
  const xs = corners.map(([x]) => x);
  const ys = corners.map(([, y]) => y);

  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

function renderedLines(element: Layer) {
  const lines = element.props.children as Line[];

  return lines.map((line) => line.type(line.props).props);
}

beforeAll(() => {
  vi.stubGlobal("document", {
    createElement: () => ({
      getContext: () => ({
        font: "",
        measureText: (text: string) => ({ width: text.length * CHAR_WIDTH }),
      }),
    }),
  });
});

afterAll(() => {
  vi.unstubAllGlobals();
});

describe("text layer of a PDF page", () => {
  it("covers exactly the shown sheet for every page rotation and turn", () => {
    for (const rotation of TURNS)
      for (const turn of TURNS) {
        const [shownWidth, shownHeight] = turnedSize(WIDTH, HEIGHT, turn);

        expect(
          coveredBox(layer(rotation, turn)),
          `${rotation}/${turn}`,
        ).toEqual([0, 0, shownWidth * SCALE, shownHeight * SCALE]);
      }
  });

  it("puts the top left of a page turned by the PDF itself at the top right", () => {
    const turned = layer(90);

    expect(turned.props.style).toMatchObject({
      width: HEIGHT * SCALE,
      height: WIDTH * SCALE,
    });
    expect(apply(matrixOf(turned), [0, 0])).toEqual([WIDTH * SCALE, 0]);
  });

  it("places each line on its box, stretched to its width, ending in a line break", () => {
    const pageWidth = HEIGHT;
    const pageHeight = WIDTH;
    const [x, y, w, h] = LINE.b;
    const fontSize = h * pageHeight * SCALE;
    const natural = (LINE.t.length * CHAR_WIDTH * fontSize) / MEASURE_SIZE;
    const [line] = renderedLines(layer(90));

    expect(line.style).toEqual({
      left: x * pageWidth * SCALE,
      top: y * pageHeight * SCALE,
      fontSize,
      transform: `scaleX(${(w * pageWidth * SCALE) / natural})`,
    });
    expect(line.children).toBe("Hallo\n");
  });
});
