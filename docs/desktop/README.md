# Helox OS: The desktop and its apps

What is on the desktop, and how the apps that are programs of their own (COSMIC Files, Term and Edit) live beside it.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

## What is on the desktop

| | |
|---|---|
| Files | COSMIC Files, Redox's port of the file manager of the COSMIC desktop: a program of its own, in a window of its own over the desktop (see "Apps that are programs of their own") |
| Terminal | COSMIC Term, likewise, with bash as its shell (started through `webdesk-shell`, see below) |
| Text editor | COSMIC Edit, likewise |
| Web browser | Firefox, Redox's port of it: a program of its own, in a window of its own (see "Firefox") |
| Settings | Keyboard layout, language (Portuguese or English), time zone, and the password of the person signed in |
| System monitor | Processor, memory and disk in use, how the first two went over the last two minutes, and the processes |
| Meters | At the right of the top strip: processor, memory, disk and network, each a small drawing that opens into its figures; made of the same parts as the System monitor (`shell/src/meters.tsx`). The network one also lists the wireless networks, to join one or leave it from there (the same part as in Settings, `shell/src/Wireless.tsx`), and its sign tells cable from wireless |
| At rest when covered | Under a window as large as the screen that lets nothing show through, the desktop stops what moves on it (the dock's cloth, the turning rings, the backdrop's gauges): drawn without a graphics card, they took seven tenths of a processor for a picture nobody saw. The top strip goes on; so does everything while the dock is called up or a panel is open over the window. A see-through window (the terminal) does not count: Orbital's list of windows tells the two apart (`shell/src/App.tsx`, `covered`) |
| Notices | Short messages at the top right, from the desktop or from an app (`shell.notify`), gone after a few seconds |
| Screenshot and recording | Print Screen, Ctrl+Alt+S or the camera in the strip: a picture of the whole screen, the windows of every program included, in the Pictures folder. Ctrl+Alt+R or the button beside the camera: a recording of the screen, started and ended, in the Videos folder ("The record of a session") |
| Volume | A button in the strip, on machines whose sound the system can play: a slider from 0 to 100 and a mute button; a short note is played at the loudness chosen. The bridge reads and writes Redox's mixer (`/scheme/audio/volume`; `sound.status`, `sound.volume`) |
| App list | Alt+Space or the mark at the left of the top strip: type part of a name (the program's own too: "firefox" finds the browser), Enter opens it |
| Shortcuts | Alt+Tab goes round the windows, Alt+F4 closes the one in front, Ctrl+Alt+T opens a terminal, Ctrl+Alt+L locks the screen, Ctrl+Alt+S takes a screenshot |
| Locked screen | Everything stays open behind it; the password of the person signed in opens it |

Text copied in one program can be pasted in any other: the desktop's pages, the COSMIC apps and Firefox all use
Orbital's clipboard (`/scheme/orbital/clipboard`: a letter for the kind, `t` for text, and then the text). Files
copied or cut in the file manager can be pasted in another of its windows. A picture copied in Firefox can be pasted
in the file manager, where it becomes a file, and one is kept as a data URI (`d`, a PNG in base64). Formatted text
stays inside the program it was copied in. What was copied is wiped when the session ends (`websession`).

## Apps that are programs of their own

Since 2026-12-04 the desktop no longer tries to be every app. What belongs to the desktop itself stays a
web page (the strip, the dock, the app list, the meters, the System monitor, Settings, the locked screen);
an app that already exists for Redox is used as it is, in a window of its own that Orbital manages, and
only its colours are ours. Today those are the file manager, the terminal and the text editor of the
COSMIC desktop (`cosmic-files`, `cosmic-term`, `cosmic-edit`), which Redox's desktop image already has,
and Firefox, which has a section of its own below.

- **Starting one.** The dock and the app list know these apps by a name (`native` in `shell/src/apps.ts`).
  The desktop asks the bridge (`app.start`), the bridge asks the session's root script on its line
  (`start files|terminal|editor|browser`), and the script, which knows the four names and no others, runs
  the program as the person signed in, in the desktop's language. The script starts it, not the bridge,
  because the script has one thread (see the fork defect under "Known problems").
- **The terminal's shell.** COSMIC Term starts the shell named by `SHELL`, which the session sets to
  `webdesk-shell`: it names the shell's group as the terminal's foreground group and becomes bash. On
  Redox a new pseudo-terminal has no foreground group, and bash, finding itself in the background, gave up
  job control. Ctrl+C needed a change to Redox as well (`recipe/base/ptyd-foreground-signal.patch`). It
  also names the terminal in `TTY`, where Redox's `sudo`, `su` and `passwd` look for the terminal to ask
  the password on; without it `sudo` said "a terminal is required to authenticate".
- **The desktop stays behind.** Its window is marked as a desktop (`GDK_WINDOW_TYPE_HINT_DESKTOP`), which
  our change to GTK's Orbital back end turns into a window Orbital keeps at the back
  (`recipe/gtk3/desktop-window.patch`); Orbital, changed, still gives it the keyboard when it is clicked
  (`recipe/orbital/1-back-window-focus.patch`). For what the desktop shows over everything (the app list,
  the locked screen) the page asks to be in front (`program.front` in `shell/src/program.ts`), and goes
  back behind when an app is opened. A menu or a meter's panel of the strip does not bring the desktop in
  front, which would hide the window in use: the page says where the menu is (`program.over`; in its own measure, which `webdesk-view` turns
  into the screen's dots: GTK's Orbital back end enlarges a page on a dense screen, 1920 by 1080 being
  1634 of the page's units wide), and Orbital,
  changed, draws the desktop over the other windows at that place only and hands it the pointer there
  (`recipe/orbital/6-desktop-over-windows.patch`). A click on another window closes the menu (the page
  sees its window lose the keyboard); when the menu or the app list closes otherwise, the window that had
  the keyboard gets it back.
- **The strip stays free.** Orbital, changed, keeps new and maximized windows out of the rows named in
  `/usr/share/ui/orbital.toml` (`work_area_top`, `work_area_bottom`: 33 and 0 pixels, set in
  `config/my-webdesk.toml`; `recipe/orbital/2-work-area.patch`). The bottom is left to windows: a
  maximized window reaches the screen's edge, and the dock comes up over it when the pointer touches the
  last two rows.
- **Colours.** COSMIC apps read their theme from files, one to a setting. `theme/cosmic-theme-gen` (a
  program for the host, built against the revision of libcosmic the apps were built with) writes them
  from Helox's colours into `theme/cosmic/`, which the image has as `/usr/share/cosmic`. To change a
  colour: edit `theme/cosmic-theme-gen/src/main.rs`, then
  `cargo +nightly build --release && ./target/release/cosmic-theme-gen ..` in that folder.
  The same folder holds one setting of the terminal that is not a colour, written by hand: its ground is
  see-through (`com.system76.CosmicTerm/v1/opacity`, 75 of 100), so the backdrop shows behind what is
  typed; its header stays solid.

- **Tabs and key combinations.** Orbital, changed, lists the windows (`/scheme/orbital/windows`: a line
  for each, and it takes `focus N`, `hide N`, `close N`; `recipe/orbital/3-window-list.patch`). The window
  program reads the list a few times a second and tells the desktop's page of each change; the strip
  shows a tab for each window, of either kind (`shell/src/outside.ts`, `Taskbar.tsx`): a press brings the
  window up, a press on the tab of the one in use puts it out of sight. The desktop's key combinations
  (Alt+Tab, Alt+F4, Alt+Space, Ctrl+Alt+T, Ctrl+Alt+L, Ctrl+Alt+S) go to the desktop's window whichever
  window has the keyboard (`desktop_keys` in `orbital.toml`; `recipe/orbital/4-desktop-keys.patch`), and
  the desktop acts on the window in use: Alt+Tab brings up the one left alone the longest.
- **The desktop's own apps** (Settings, the System monitor, the installer, About) are pages, each in a
  window the window program opens for it (`webdesk-view.c`, "Windows outside the desktop's page"), with
  the title bar Orbital draws, in Helox's colours (`orbital.toml` and the buttons in `theme/orbital/`).
  So one of them and a program's window can be seen side by side.

Not there yet: the dock does not mark the COSMIC programs as running. Nothing opens a picture: the
desktop's picture viewer went with its file manager, and COSMIC Files has no app to hand one to. The window
list is read by asking again and again (every 300 ms), since Orbital has no way yet to tell of a change.

## The dock's icons

The dock shows each app with an icon in colour inside its ring, which alone is in the desktop's own
light: the apps of the Fluent icon theme for Linux, by Vince Liuice (GPL-3.0, chosen on 2026-12-14 among
six sets), kept in `shell/static/icons/fluent-linux/`, each app naming its icon. The browser has the icon
this build of Firefox carries (the fox itself is Mozilla's mark, for its own builds; the theme's drawing of
it is left out of the dock for that reason). A press of the right button on an icon opens the icons to
choose another for that app from: that set (1312), Microsoft's Fluent colour icons (199, MIT licence,
`shell/static/icons/fluent/`, the dock's set before) and Microsoft's Fluent Emoji, flat (1591, MIT licence,
`shell/static/icons/emoji/`), narrowed down by the words typed in the search box: each word has to begin a
word of the icon's name or one of the words kept for it in Portuguese and English
(`shell/static/icons/words.js`), so `jogo`, `game`, `terminal` and `navegador` all find something, and
`te` finds the telephone and not the battery. The choice is kept for the person (`shell/src/icons.ts`).

After the desktop's own eight, behind a divider, come the apps that packages installed: what Redox's
packages leave in `/usr/share/ui/apps` (a file for each program with a window: its name and the program
to start, as Redox's own launcher reads them). The bridge lists them and the dock asks again every few
seconds, so `sudo pkg install neverball` in a terminal brings the game's icon to the dock, and to the app
list, without a new sign-in. Each gets the set's icon for that program, found by its binary or its name
among the 5118 names the theme knows programs by (`shell/static/icons/fluent-linux-names.js`), else one for
what its name says of it, until a person chooses one. It is started through the session's script, by the name of its entry: the script reads the
entry itself for the program. Not shown: the three COSMIC apps the dock has already, and Netsurf, Viewer,
ffplay and Redox's installer, which the image brings. After them come the sites installed as apps in Firefox, with
their own icons (see "Sites as apps" in [Firefox](../firefox/README.md)). Before 2026-12-10 the
icons were line drawings in the desktop's light, on a disc; they come back with a file, read at sign-in:

```bash
echo neon | sudo tee /etc/webdesk/dock-icons
```

(Tried and left: each app's own icon, cut round or not, Icons8's Flat Color Icons, and on 2026-12-14
Papirus, WhiteSur, Solar's duotone icons in the desktop's light and Streamline's Plump Color. Tela circle
was liked too, but its repository gives no licence, so it cannot be carried.)

## Alt+Tab

Holding Alt and pressing Tab shows the open windows as holograms, one behind the other, deeper and to the
right, over a floor of rings that mirrors them: the one that letting go of Alt brings up is in front, and
each Tab sends it past the eye and brings the next forward (`shell/src/Switcher.tsx`). The pictures are
Orbital's (`recipe/orbital/9d-window-pictures.patch`), which the window program hands to the page as
`helox-window:N`; each is made into light once (its colours mostly taken away, lines as on a screen).
The engine here has no perspective of its own, so a turned window is drawn on a canvas in upright strips,
each as high as that part of the window stands from the eye, and only as many as keep the edges' steps
under the line drawn over them. A move takes its place from the clock (a quarter of a second, however many
frames come), and the desktop under it stands still meanwhile. In a VM: a frame every 37 ms, 12 of them
drawing, where the turned ring before it took 96, 47 drawing, and a second to go one window on.
