/** The icon of the set an installed app gets until a person chooses one: by what its name says of it,
 *  else the set's picture of apps. */
const GUESSES: [RegExp, string][] = [
  [/ball|putt|doom|quake|duke|craft|mario|game|chess|puzzle|tetris|2048|sm64|jazz|tafl|cube/i, "puzzle-piece"],
  [/periodic|chem|molecul|science/i, "molecule"],
  [/play|video|movie|ffmpeg|mpv/i, "video"],
  [/music|audio|sound|radio/i, "headphones"],
  [/image|photo|picture|view|paint|draw|gimp/i, "image"],
  [/edit|text|note|sodium|write/i, "document-edit"],
  [/term|shell|console/i, "code-block"],
  [/web|browser|surf|net/i, "globe"],
  [/mail/i, "mail"],
  [/chat|irc|talk/i, "chat"],
  [/calc|number|math/i, "number-symbol-square"],
  [/read|book|pdf|doc/i, "book-open"],
  [/file|folder|disk/i, "document-folder"],
  [/clock|time|calendar/i, "clock"],
  [/dos|emul|box|vm/i, "laptop"],
];

export const guessIcon = (name: string, binary: string) => GUESSES.find(([about]) => about.test(`${name} ${binary}`))?.[1] ?? "apps";
