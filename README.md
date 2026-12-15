# Helox OS

[Redox OS](https://www.redox-os.org/), the microkernel system written in Rust, with a desktop made of web
pages, Firefox, and the work it took to run on a real PC. Experimental.

**[helox-os.dev](https://helox-os.dev)**: what it is, on video, and the
[documentation](https://helox-os.dev/docs).

[![Helox starting, its desktop, windows being arranged, a terminal where pkg installs htop, Firefox, and Alt+Tab](docs/media/helox-tour.webp)](https://helox-os.dev)

*Recorded in a virtual machine and speeded up.*

## Try it

On Linux, with a USB stick of 8 GB or more **whose contents are lost**:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/danilosampaio/helox-os/main/make-stick.sh | bash
```

It downloads the image, asks which stick, writes it and checks it. Start the machine from the stick (UEFI,
Secure Boot off, 4 GB of memory) and sign in as `user`, with no password. Nothing on the machine's disks is
touched, unless you open the installer. [Getting started](https://helox-os.dev/docs/getting-started)
goes on from there.

It has been tried on one machine so far, a Beelink SER9 (Ryzen AI 9 HX 370). What does not work yet is in
[known problems](docs/known-problems/README.md).

## What Helox adds to Redox

- A desktop, sign-in screen, Settings, System monitor and installer made of web pages, over Redox's own
  window system ([architecture](docs/architecture/README.md), and [what it costs](docs/benchmark/README.md)).
- [Firefox](docs/firefox/README.md), with sound.
- An installer that puts Helox beside the system already on the disk, and [updates](https://helox-os.dev/docs/updates) from inside it.
- Drivers for an Intel Wi-Fi card (AX200) and a Realtek network card (RTL8125), and the rest of what
  [a real PC](docs/real-hardware/README.md) asked for.
- [Fixes](https://helox-os.dev/docs/fixes) and [improvements](https://helox-os.dev/docs/improvements)
  to Redox's own code, each kept as a patch under `recipe/`, with a page that tells what was seen, the cause and the change.

## Documentation

The [site](https://helox-os.dev/docs) is the place to start. For work on Helox itself, in this repository:

| | |
|---|---|
| [build](docs/build/README.md) | What is in the repository, building the image, running it in a virtual machine |
| [architecture](docs/architecture/README.md) | What takes the place of what in Redox, what each part is made with, who runs as whom |
| [desktop](docs/desktop/README.md) | What is on the desktop, and the apps that are programs of their own |
| [real-hardware](docs/real-hardware/README.md) | The stick step by step, the record of a session, installing, releases, the wireless network |
| [redox](docs/redox/README.md) | Every change kept to Redox's code, and how to move to a newer Redox |
| [redox-pitfalls](docs/redox-pitfalls/README.md) | What Redox does differently from what a Linux program expects |
| [firefox](docs/firefox/README.md), [benchmark](docs/benchmark/README.md), [known-problems](docs/known-problems/README.md), [history](docs/history/README.md) | |

For work with Claude Code there are skills in `.claude/skills/`.

## Licence

Helox's own code is under the MIT licence ([LICENSE](LICENSE)), as Redox's is. What it ships from others keeps its own: the Fluent icon theme for Linux is GPL-3.0 ([shell/static/icons/fluent-linux/COPYING](shell/static/icons/fluent-linux/COPYING)), Microsoft's Fluent icons and emoji are MIT ([shell/static/icons/README.md](shell/static/icons/README.md)), ext4's tools for the installer are GPL-2.0 ([recipe/helox-e2fsprogs](recipe/helox-e2fsprogs/recipe.toml) has the address of their source and our patch to it), the wireless card's firmware is Intel's ([firmware/LICENCE.iwlwifi_firmware](firmware/LICENCE.iwlwifi_firmware)), and Redox, Firefox, WebKit and the COSMIC apps come under theirs. Helox is not made or endorsed by the Redox OS nonprofit.
