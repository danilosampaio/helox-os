# Icons in colour, for the dock

`fluent/`: Fluent UI System Color Icons, by Microsoft Corporation, MIT licence
(https://github.com/microsoft/fluentui-system-icons), the whole set, each icon at its largest size, as the
Iconify project packages it (`@iconify-json/fluent-color`), named as there. `shell/src/fluent.ts` lists the
names: the dock shows the one each app names, and a person can choose another for an app from the list.

`emoji/`: Fluent Emoji, flat, by Microsoft Corporation, MIT licence
(https://github.com/microsoft/fluentui-emoji), as the Iconify project packages it
(`@iconify-json/fluent-emoji-flat` 1.2.6), named as there: 1591 of its 3174 icons, the ones left when the
five skin-tone variants of each figure of a person are taken out (each figure is there once, in the set's
own yellow). `shell/src/emoji.ts` lists the names; the dock names an icon of this set `emoji/NAME`.

`words.js`: more words to find each icon by in the picker's search than its name, in Portuguese and
English, loaded when the picker opens. For the icons of `emoji/` they are the names and keywords that
Unicode CLDR 49 gives each emoji in those two languages (`cldr-annotations-full` and
`cldr-annotations-derived-full`, Unicode licence: `words-LICENSE.txt`); for those of `fluent/`, the words
of each name put into Portuguese by us; and for both, the words a program is looked for by (terminal,
browser, files). Small letters, no accents; a word of the name itself is not repeated.
