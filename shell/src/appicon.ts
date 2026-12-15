/** The icon an installed app gets until a person chooses one, of the set in static/icons/fluent-linux/: the
 *  one the set has for that program, found by its binary or its name among the names programs are known
 *  by (static/icons/fluent-linux-names.js), else one for its kind, by what its name says of it, else the
 *  set's picture of an app. */
const GUESSES: [RegExp, string][] = [
  [/ball|putt|quake|duke|craft|mario|game|puzzle|tetris|sm64|jazz|tafl|cube/i, "applications-games"],
  [/periodic|chem|molecul|science/i, "applications-science"],
  [/play|video|movie|ffmpeg|mpv/i, "smplayer"],
  [/music|audio|sound|radio/i, "gnome-music"],
  [/image|photo|picture|view|paint|draw/i, "accessories-image-viewer"],
  [/edit|text|note|sodium|write/i, "text-editor"],
  [/term|shell|console/i, "terminal"],
  [/web|browser|surf|net/i, "web-browser"],
  [/mail/i, "internet-mail"],
  [/chat|irc|talk/i, "polari"],
  [/calc|number|math/i, "calc"],
  [/read|book|pdf|doc/i, "accessories-dictionary"],
  [/file|folder|disk/i, "file-manager"],
  [/clock|time|calendar/i, "preferences-system-time"],
  [/dos|emul|box|vm/i, "qemu-launcher"],
];

/** The names of fluent-linux-names.js, in small letters, and the icon each is. */
export type Names = Record<string, string>;

export function guessIcon(name: string, binary: string, names: Names | null): string {
  const said = name.toLowerCase();
  const own = [binary.toLowerCase().split("/").pop() ?? "", said, said.replace(/\s+/g, "-"), said.replace(/\s+/g, "")]
    .map((one) => names?.[one])
    .find(Boolean);
  return `fluent-linux/${own ?? GUESSES.find(([about]) => about.test(`${name} ${binary}`))?.[1] ?? "application-default-icon"}`;
}
