const LINK_TARGET = /\]\([^)]*\)/g;
const WORDS_PER_MINUTE = 200;

export function countWords(text: string, lang: string) {
  const segmenter = new Intl.Segmenter(lang, { granularity: "word" });
  let words = 0;

  for (const segment of segmenter.segment(text.replace(LINK_TARGET, "]")))
    if (segment.isWordLike) words += 1;

  return words;
}

export function readingMinutes(words: number) {
  return Math.max(1, Math.round(words / WORDS_PER_MINUTE));
}
