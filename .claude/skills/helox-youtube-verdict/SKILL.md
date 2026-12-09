---
name: helox-youtube-verdict
description: Read how much YouTube trusts a browser session (the length of its integrity token) on Helox's Firefox or on a Firefox on Linux, to find what makes YouTube or Google refuse or challenge Helox. Use when a video does not play, "sign in to confirm you are not a bot" or a robot check appears, or before and after a change to what Firefox tells sites (time zone, screen, pointer, sound devices).
---

# YouTube's verdict

YouTube's player asks its server for an integrity token and the token's length tells the verdict:

| Length | Meaning |
|---|---|
| 80 | clean |
| 84 | accepted with one mark: plays |
| 88 | low trust: refused about nine times in ten |
| 92 | seen once |

The token is in the answer to `api/jnn/v1/GenerateIT` or to `youtubei/v1/att/log` (`returnIntegrityToken`).

## Reading it

The tools are kept outside the repository, in `~/github/helox-os-packages/firefox-port/youtube-verdict/`:

- `firefox.cfg` and `autoconfig.js`: Firefox's own start-up configuration, which writes each attestation
  request and answer to `/tmp/cap/`. `autoconfig.js` goes in `defaults/pref/` of the Firefox folder,
  `firefox.cfg` beside the program. It needs `general.config.sandbox_enabled=false`, which works on
  Helox's Firefox, Nightly and ESR, not on a release build.
- `capdec.js FILE...` (node): prints the route and the token's length for each capture.
- `fed.sh LABEL [pref=value ...]`: one reading with a Firefox on this machine and a new profile.
- `step.py`, `fast.py`, `batch.py`: readings in the running VM (they use `vmtest/live/qmp.py` and
  `ser.sh`), each with a Firefox started anew.
- `env2.html`, `env3.html`, `serve.py`: a page that prints what the browser tells a site, to compare two
  browsers side by side.

The scripts name a scratch folder of the session that wrote them at their top (`S=`, `T=`): point it at the
current one first.

## What is known to mark a session

- The time zone "UTC": 88 by itself. Helox sets `TZ` from the zone chosen in Settings.
- A screen of an unusual size (1920x1047, 1920x1050, 1900x1000): 84. The Wayland window tells Firefox the
  whole screen.
- No mouse (Firefox 150 with no fine pointer): 88.
- Many new sessions at once from one IPv4 address mark each other.
- A browser under automation (`navigator.webdriver`, as with WebDriver BiDi) is sent to Google's robot
  check at once: never judge Google Search through an automated browser. Without automation, start
  Firefox on a URL and read where it ended from `places.sqlite` of its profile.

## Rules

- Small batteries: two sessions at a time, nothing else running against YouTube while a VM reading is
  taken. The network is a shared address; a burst spoils the next readings for everybody on it.
- Mozilla's builds update themselves in the middle of a test: `distribution/policies.json` with
  `{"policies":{"DisableAppUpdate":true}}`.
- Change one thing between two readings, and repeat a reading before believing it: the first Firefox
  after a boot often gets 84.
- Never put the user's address or account in a request or a report.
