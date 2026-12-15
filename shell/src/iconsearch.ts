/** Without accents and in small letters: "música" finds "musica", and "Game" finds "game". */
export const plain = (text: string) => text.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "");

/**
 * The icons that what was typed finds: every word typed has to begin a word of the icon's name (which is in
 * English; an icon of the second set is named `emoji/NAME`) or one of the words kept for it in Portuguese
 * and English (`words`, from static/icons/words.js, when it has come). Those found by their name come first.
 * With nothing typed, all of them.
 */
export function searchIcons(all: readonly string[], asked: string, words: Record<string, string> | null): readonly string[] {
  const wanted = plain(asked).split(/[\s-]+/).filter(Boolean);
  if (!wanted.length) return all;
  const begins = (among: string[], word: string) => among.some((one) => one.startsWith(word));
  const byName: string[] = [];
  const byWords: string[] = [];
  for (const icon of all) {
    const name = icon.replace(/^[a-z-]+\//, "").toLowerCase().split(/[-._]/);
    if (wanted.every((word) => begins(name, word))) byName.push(icon);
    else if (words && wanted.every((word) => begins([...name, ...(words[icon] ?? "").split(" ")], word))) byWords.push(icon);
  }
  return [...byName, ...byWords];
}
