import { compose, sheetMatrix, turnedSize, type Turn } from "./marks";
import type { PageLine, PageText } from "./pageText";

const MEASURE_SIZE = 100;
let measuring: CanvasRenderingContext2D | null = null;

function naturalWidth(text: string, fontSize: number) {
  measuring ??= document.createElement("canvas").getContext("2d");
  if (!measuring) return 0;
  measuring.font = `${MEASURE_SIZE}px sans-serif`;

  return (measuring.measureText(text).width * fontSize) / MEASURE_SIZE;
}

interface Placed {
  width: number;
  height: number;
  scale: number;
}

function TextLine({ line, place }: { line: PageLine; place: Placed }) {
  const [x, y, w, h] = line.b;
  const { width, height, scale } = place;
  const fontSize = h * height * scale;
  const natural = naturalWidth(line.t, fontSize);
  const stretch = natural > 0 ? (w * width * scale) / natural : 1;

  return (
    <span
      style={{
        left: x * width * scale,
        top: y * height * scale,
        fontSize,
        transform: `scaleX(${stretch})`,
      }}
    >
      {line.t + "\n"}
    </span>
  );
}

export function TextLayer({
  text,
  width,
  height,
  turn,
  scale,
}: {
  text: PageText;
  width: number;
  height: number;
  turn: Turn;
  scale: number;
}) {
  const [pageWidth, pageHeight] = turnedSize(width, height, text.rotation);
  const [a, b, c, d, e, f] = compose(
    sheetMatrix(pageWidth, pageHeight, text.rotation),
    sheetMatrix(width, height, turn),
  );
  const place = { width: pageWidth, height: pageHeight, scale };

  return (
    <div
      className="pagetext"
      style={{
        width: pageWidth * scale,
        height: pageHeight * scale,
        transform: `matrix(${a}, ${b}, ${c}, ${d}, ${e * scale}, ${f * scale})`,
      }}
    >
      {text.lines.map((line, index) => (
        <TextLine key={index} line={line} place={place} />
      ))}
    </div>
  );
}
