# Helox OS: On a real machine

The USB stick step by step, the record a session leaves on it, installing Helox beside another system, the wireless network, and testing a driver on a real card.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

## Put Helox on a USB stick and start a real machine from it

Starting a machine from the stick changes nothing on it: the whole system is read into memory and runs
from there, and no disk of the machine is touched unless the Install app is used (next section). Nothing
done in such a session is kept, except its record: what the system says while it runs, and screenshots and
recordings of its screen, are written to the stick itself, into files of a partition made for that ("The
record of a session", below).

What the machine needs: UEFI firmware with Secure Boot off (`mokutil --sb-state` on Linux tells), about
4 GB of memory or more (2.5 GB for the image, 1.5 GB for a session), and a stick of 8 GB or more, **whose
contents are lost**.

**Without the repository**, on Linux, one line does it all with the published image: it
downloads the image (about 540 MB), checks it, lists the USB disks it fits on, writes only after the
disk's name is typed, and reads the stick back to compare:

```bash
curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/danilosampaio/helox-os/main/make-stick.sh | bash
```

(That line works once this repository is public and has a release tagged `live`: until then,
`./make-stick.sh` in a copy of the repository, as below. That release carries two files, replaced when a
new image is published, made from a built image with `zstd -T0 -19 redox-live.iso -o helox-live.iso.zst`
and `sha256sum helox-live.iso.zst > helox-live.iso.zst.sha256`; the script asks for them under those
names, at that tag and not at "the latest release", which may be one of the `packages-DAY` releases.)

**With the repository**, step by step:

1. **Build the image.** It is `redox/build/x86_64/my-webdesk/redox-live.iso`, 3.9 GB, of which 1.1 GB is
   the partition for the session's record.

   ```bash
   ./build-image.sh live
   ```

   Steps 2 to 4 are what `./make-stick.sh` does by itself: it lists the USB disks the image fits on,
   shows what is on the one chosen, writes only after the disk's name is typed, reads the stick back to
   compare, and says how to start from it (`--dry-run` shows the commands and runs none; an image may be
   named, a file or an address to download; with none it takes the newest under `images/`, else the one
   just built). By hand:

2. **Find the stick.** Plug it in and list the disks, one line each. The stick is the one with `usb` under
   TRAN and `1` under RM, of the size you expect; its name is in the first column (`sda`, `sdb`, ...). Be
   sure of it: the next step erases whatever disk is named.

   ```bash
   lsblk -d -o NAME,SIZE,TRAN,RM,MODEL
   ```

   Then see whether anything of the stick is mounted, with its name in the place of `sdX`. A path under
   MOUNTPOINTS means it is: unmount it first, with `sudo umount /dev/sdX*`.

   ```bash
   lsblk -o NAME,SIZE,MOUNTPOINTS /dev/sdX
   ```

3. **Write the image to it**, with the stick's name in the place of `sdX` (the whole disk, `sdX`, not a
   partition like `sdX1`). It takes several minutes (4 GB at the stick's own pace, about 10 MB/s on a
   USB 2 stick) and ends by itself. `oflag=direct` makes the count it shows the bytes that are on the
   stick: without it the count runs to the end in seconds, and the command then stands still for all
   those minutes while the writing really happens, which looks like a hang and is not one.

   ```bash
   sudo dd if=redox/build/x86_64/my-webdesk/redox-live.iso of=/dev/sdX bs=4M oflag=direct conv=fsync status=progress
   ```

4. **Check what was written.** This reads the stick back and compares it with the image; it prints
   `written correctly` when they are the same.

   ```bash
   sudo cmp -n "$(stat -c %s redox/build/x86_64/my-webdesk/redox-live.iso)" \
     redox/build/x86_64/my-webdesk/redox-live.iso /dev/sdX && echo "written correctly"
   ```

   To see the stick start before restarting anything, a VM can be started from it. The first line lets
   your user read the stick (until it is unplugged); the VM is given it read-only, so this start leaves
   no log on it.

   ```bash
   sudo setfacl -m "u:${USER}:r" /dev/sdX
   qemu-system-x86_64 -machine q35 -enable-kvm -cpu host -m 6144 \
     -bios /usr/share/edk2/ovmf/OVMF_CODE.fd -device qemu-xhci -device usb-tablet -vga std \
     -device e1000,netdev=net0 -netdev user,id=net0 \
     -drive file=/dev/sdX,format=raw,if=none,id=stick,readonly=on \
     -device usb-storage,drive=stick,bootindex=0
   ```

   The same command with the image's path in the place of `/dev/sdX` (and without the first line) starts
   the image itself as if it were a stick.

5. **Start the machine from the stick.** Restart with the stick in, and at power-on press the key of the
   firmware's boot menu (often F12, F10, F8 or Esc; F2 or Del open the setup, where the boot order is)
   and choose the stick, listed by its maker's name or as "UEFI: USB".

6. **What should be seen:** a few lines of the boot loader's text for a moment, then rings of light on a
   dark ground while the system loads, with a thin line under them that fills as the stick is read (2 GB:
   from half a minute to a few minutes), then the sign-in screen with a clock. Sign in as `user` with no password. The desktop has a strip at the top and a dock at the
   bottom; the session menu at the top right shuts the machine down.

### The record of a session

A machine started from the stick has no serial line to read, so the system keeps its own account of the
start on the stick: text, pictures of the screen and recordings of it, tied together by numbers so that a
moment of the text leads to its picture and a picture to its moment of the text.

**Where.** The image has a fourth partition, FAT32, named `Helox logs` (`HELOX LOGS` as a volume), written block by block by
`build-image.sh` with three files of a fixed size: `helox.map` (where the other two lie), `helox.log`
(96 MB, made full of empty lines) and `media.tar` (1000 MB, an archive with only a note in it). Helox has
no FAT: `helox-logs` (root, from start-up; `recipe/webdesk/helox-logs.c`) finds the blocks of those files
through the map and writes over them. On any other system they are an ordinary text file and an ordinary
archive.

**The text**, `helox.log`, gets once a second what is new in

- the console, as the kernel keeps it (`/scheme/sys/log`): the kernel's own lines and those of every
  driver and service, which is what a serial line would show, crashes of programs with their registers
  and stack included;
- the log files of the session: `/tmp/webdesk-session.log` (the session script, the sign-in screen,
  Firefox, the apps), `/tmp/webdesk-NAME/session.log` and `bridge.log` (a person's desktop, with what its
  page says on its console and each load of the page), and any other `/tmp/*.log`. The session script also says how each program it started ended (`websession: /usr/bin/cosmic-files ended with
  status 139`): 0 by itself, 137 killed at sign-out, another number an error, 128 and more a signal.
- which programs started and which ended (`programs`), and the list of the windows on the screen whenever
  it changes (`windows`);
- a line for every picture and recording (`capture`).

Each piece is headed by the time (UTC) and where it is from. On top of that:

- `helox-report` (root, from start-up) says on the console, 20 seconds and 3 minutes after the start and
  then every 5 minutes, how the network stands (addresses, routes, name servers, the router and 1.1.1.1
  pinged, a name looked up and two files fetched from Redox's package server, with the times each step
  took), which interrupts came, the disks and schemes there are, and what is running; `helox-report now`
  says it on demand;
- the RTL8125 driver says every ten seconds in which anything changed how many interrupts it got and for
  what causes, how many packets it received (and how many of them damaged) and sent (and gave up), and the
  state of the link with its speed; `helox-net` says what the DHCP client answered, in full;
- before the kernel is told to shut down or restart, the session script says so in its log and has the log
  written out (`helox-logs flush`): a machine that then stays on shows in its log that it got that far.

**The pictures.** Screenshots and recordings of the screen are a thing of every Helox system, with or
without such a stick: `helox-logs` takes them, of the whole screen, every program's windows and the pointer
included, and keeps each as a file of whoever is signed in.

| Asked for with | What is kept |
|---|---|
| Ctrl+Alt+S, Print Screen, or the camera in the strip | A screenshot: `Captura de tela DATE TIME UTC.png` in the person's Pictures folder |
| Ctrl+Alt+R, or the button beside the camera | Starts a recording of the screen, and ends it: `Gravação de tela DATE TIME UTC.avi` in the Videos folder, an AVI file of JPEG frames, about three a second, any player's fare. While it runs the button is red and a red bar lies along the top of the screen. It ends by itself after ten minutes, or when the system is shut down |

A notice on the desktop says where the file is, and a small panel at the top of the screen ("E012: captura
guardada", "O que aconteceu? (opcional)") takes a few words about what went wrong: Enter or "Guardar"
keeps them in a text file beside the picture or the recording, under the same name ending in `.txt`;
"Pular", Escape, or leaving the panel alone for 45 seconds adds nothing; "Cancelar captura" is for one taken
by mistake: the file is removed, and the log says under the event's number that it was cancelled (what
was already written to the stick stays there). The sign-in screen has the two buttons and the panel as
well: with nobody signed in the picture goes to the record only. The panel is drawn over whatever
window is in use, which keeps the keyboard until the panel is clicked. The keys work wherever the keyboard is, with the desktop's
page dead as well: Orbital counts them (`recipe/orbital/7-screen-capture.patch`) and gives the screen to
`helox-logs`. The session tells it who is signed in (`/tmp/helox-session-user`); it tells the desktop
whether a recording runs (`/tmp/helox-logs.status`) and what it kept (`/tmp/helox-logs.event`).

On a system that keeps its record on the stick, each of them also goes to `media.tar`, in a folder named
after the start of the system (`20261207-132431/`), as an event with a number: `E012` when a person asked
for it, `A012` when nobody did. The number is in the file's name (`E012-screenshot-132459.png`), drawn
with the time in the picture's bottom left corner (in every frame of a recording too), and in the line the
log has at that moment (`[13:24:59 capture]` / `E012 screenshot ...: kept as
20261207-132431/E012-screenshot-132459.png`). There, besides:

- the keys work on the sign-in screen too, where nobody's folders are to be had;
- nobody asking, a screenshot is kept when the console reports a crash (a program's exception, a panic),
  and one a minute while the screen changes;
- with each screenshot a person asked for, at both ends of a recording and with the screenshot of a crash,
  `helox-report`'s account of the system goes to the log by itself, and the log says every 5 seconds how
  far a recording is;
- what a person writes about a screenshot or a recording (below) reaches the log as
  `E012 description: ...`. (The window program writes the words to `/tmp/webdesk-NAME/notes.log`, one of
  the files the log follows.)

A bar flashes blue along the top when a screenshot was kept. Each start adds to the ones before; a log
three quarters full, or an archive seven eighths full, is started over at the next start.

**To read it**, back on Linux with the stick in (no root needed):

```bash
./read-stick-logs.py
```

It mounts the partition read-only through udisks, and writes under `stick-logs/<now>/` (beside the script)
a folder for each start of the system: `log.txt` (the log of that start), the pictures and recordings, for each recording a
folder with one frame of it every two seconds (when `ffmpeg` is installed), and `events.md`, the list of
the events with the time, the file, the line of `log.txt` each one happened at and what the person wrote
about it, followed by the lines of the log that look like trouble (crashes, panics, errors, things that
failed), each with its line number. By hand:
`udisksctl mount -b /dev/sdX4`, then `cat -s "/run/media/$USER/HELOX LOGS/helox.log"` and
`tar -xf "/run/media/$USER/HELOX LOGS/media.tar"`.

In Claude Code, `/helox-logs` (`.claude/commands/helox-logs.md`) runs the script, looks at each event's
picture beside the log of that moment, and lists what it found before anything is changed.

The stick then holds what the session printed and showed: names of the networks around, the machine's
addresses, titles of windows, what programs wrote to their error output, whatever was on the screen when a
picture was taken. Passwords typed are not in the text, and the wireless passphrase is not either; a
recording shows what the screen showed. Writing the image to the stick again empties it. On a system
installed to a disk, `helox-logs` waits a quarter of a minute for a stick with that partition (plugged in,
it is used as above) and then keeps the same record in a file of the system's own, `/var/helox-record`
(32 MB of text and 256 MB of pictures, started over when nearly full). To read it, from Linux on the same
machine, with Helox not running (the disk is opened for reading only; root, because a disk is root's to
read):

```bash
(cd installer && cargo build --release)
sudo installer/target/release/helox-install record --disk /dev/nvme0n1 --to /tmp/helox-record
./read-stick-logs.py /tmp/helox-record
```

Started from an image without the partition and not installed, it keeps no record, only the person's own
screenshots and recordings. On a stick it only ever writes to USB disks, never to a disk inside the machine. For Helox to reach the stick it runs from, Redox's USB storage driver had to be
switched on and mended (`usbscsid-real-sticks.patch` under "Changes we keep to Redox's own code"); as a
side effect any USB stick now shows up as a disk scheme (`/scheme/disk.usb-...`), though nothing mounts it.

In a VM this works with the image as a read-only USB stick and no other disk (sign-in screen about 20 s
after power-on). On a real PC (AMD, 24 processors) it has been started five times so far (2026-12-03 and 04).
The first two times the USB keyboard and mouse stopped answering within seconds of the sign-in screen:
both causes were in Redox's USB controller driver and are mended
(`recipe/base/xhcid-usb-quiet-devices.patch`). The third time keyboard and mouse worked and the desktop
was used, and after a few minutes the whole screen stood still: the kernel's clock went wrong each time
the machine's 32-bit timer started again from zero, which a VM never shows
(`recipe/kernel/hpet-counter-rollover.patch`). The fourth time (2026-12-04) the sign-in screen was alive
and neither keyboard nor mouse answered: the USB controller driver starts each device's driver with a
fork, and now and then the new process hung on a lock that another thread held at that instant, before
any device was set up. With the machine's USB controller handed to a VM that happened in 2 starts of 9
(`recipe/base/xhcid-usb-starter.patch`; all three under "Changes we keep to Redox's own code"). The
fifth time, with that fix, keyboard and mouse worked and the system was used for 20 to 25 minutes without
standing still; told to shut down, it stayed on the picture of the rings for ever. Redox's ACPI driver
wrote the power-off state into the wrong bits of the machine's power register, which only a VM takes for
"power off", and a restart would have hung as well, the kernel waiting for a PS/2 controller that this PC
does not have (`recipe/base/acpid-shutdown-sleep-type.patch`, `recipe/kernel/reset-without-8042.patch`).
With these two the PC restarts (seen 2026-12-07) and shuts down (seen 2026-12-10) when told to. On a real machine it is Redox's own hardware
support that decides, and these are the things worth noting when trying one:

| Check | If it fails |
|---|---|
| The rings appear after choosing the stick | The firmware did not start the boot loader: Secure Boot on, or the machine starts by BIOS, not UEFI |
| The sign-in screen appears | The system did not come up: note what is on screen and how long it was left |
| The keyboard types and the pointer moves | Redox has drivers for USB and PS/2 input; a laptop's touchpad on I2C has none. A Bluetooth keyboard or mouse does nothing (Redox has no Bluetooth); a wireless set works through its own USB receiver. Plug into the machine itself, not into a hub |
| The top strip shows a network address (the last meter) | Wired network on a few Intel and Realtek cards (the RTL8125 among them); wireless on the Intel AX200 only, joined in Settings |
| The Install app lists the machine's disk | NVMe and SATA (AHCI) disks are known to Redox; a disk it does not list cannot be installed to |
| Programs open and the Terminal answers | All the machine's processors are in use since 2026-12-03; until then the kernel was built for one (see the known problems) |

To use the stick for something else afterwards, give it a new partition table and file system with the
system's disk tool (on Fedora, "Disks": Format Disk).

## Install Helox beside another system

A session started from the stick has one more app, **Install Helox**. It copies the running system to a
disk of the machine and leaves everything else on that disk as it was.

What it needs:

- **A machine that starts by UEFI**, and a disk with a GPT partition table and an EFI partition, which is
  what any system installed on such a machine has made. A machine that starts by BIOS has no place to add
  a second system without changing the first one's boot loader, and is not handled.
- **Free space on the disk, 3 GB at least, that belongs to no partition**, or a partition that may be
  erased. Where there is none, the app makes it: **Make smaller** on another system's partition, when it
  is btrfs (Fedora's) or ext4 (Ubuntu's, Debian's), or **Delete** on one that is not wanted any more. NTFS it
  cannot make smaller yet: that is done in Windows itself (Disk Management). Have a copy of what matters
  before changing partitions, whoever does it.

The steps:

1. Start from the stick, sign in, open the app list (Alt+Space) and choose **Install Helox**.
2. The app lists each disk with its partitions, what each holds, and its free stretches. Choose **Install
   here** on a free stretch and say how many gigabytes Helox gets, or **Use this partition** on one that
   may be erased (it asks to be told so). USB disks are listed and not offered.
   **Make smaller** first looks into the partition, without writing, and says how much it can give. In btrfs
   that is what comes after the last piece it has given out, less 2 GB: nothing is moved, and empty space in
   the middle does not count. In ext4 it is nearly all that is free, less 2 GB: the files at the end are
   moved towards the beginning, which may take minutes. It then shows the disk now and then, and asks how
   much to take. The change can be taken back (**Undo**) as long as nothing is installed in the new space
   and, in ext4, the other system has not been used since.
3. **Install**. A partition is made in the free space, the system is copied into it, and Helox's boot
   loader is put in the disk's EFI partition as `\EFI\helox\bootx64.efi`, beside the others. It takes
   under a minute on an SSD.
   Beside the loader, the file `partition` says which partition it is to start.
   Last, it adds an entry named "Helox" to the firmware's boot list, at its end, and asks the firmware for
   that one at the next start only.
4. **Restart now**, and take the stick out when the screen goes dark: this start is the installed Helox.
   At every start after it, **the system that was there starts as before.** To start Helox, open the
   firmware's boot menu at power-on and choose "Helox".

Where a firmware refuses the entry, the app says so and gives the other way: start from the stick once
more, and Helox's boot loader, which finds the loader that was installed, adds the entry then.

**More than one Helox on a disk.** Installed in free space beside a Helox that is there, the new one has a
folder, an entry and a partition name of its own, "Helox 2" (then "Helox 3", up to nine), and the first one's
loader is not touched: one can be kept on the releases and the other used for trying images. Each loader
starts the partition named in its `partition` file. A loader installed before 2026-12-16 has no such file and
starts the first RedoxFS partition the firmware lists, which in the VM and on the Beelink is the one with the lowest number. Installing over a Helox keeps
its folder and its entry. `helox-install record` reads the partition named "Helox"; for another one give its
number (`--partition 5`).

How a partition is made smaller (`installer/src/btrfs.rs`, `installer/src/table.rs`): btrfs keeps its
device's size in its chunk tree and in its superblock, and only those numbers change, the tree's first,
then the superblock's, and the partition's end last: the order in which Linux mounts whatever a power cut
leaves. The partition table is changed so that its first copy is sound at every moment (Linux does not
take the second by itself), and every other partition keeps its number. A file system that was not shut
down properly, a hibernated system on the disk, several disks, a single copy of btrfs's own records, or
anything not known or not in agreement with the rest: refused, with the reason. Checked by
`installer/tests/room.rs` (btrfs's own tools, the power gone at every write) and `vmtest/btrfs-linux.sh`
(the same, judged by Linux's kernel). Not done on a real machine yet.

ext4 spreads its files over the whole partition, so there something has to move, and that is the work of
ext4's own `resize2fs`, after its own `e2fsck` found nothing wrong (`recipe/helox-e2fsprogs`,
`installer/src/ext.rs`). `resize2fs` by itself is not made to be stopped: in a trial with the power cut at 16
places, two left thousands of files without their names. So it is changed here to keep what it writes over
(`resize/saved.c` in the recipe's patch). Each block in use is copied, before the first write over it, to free
space beyond the file system's new end, where `resize2fs` never writes; and while the move goes on the file
system's mark is another one, so that no system takes it for sound, and starts from it or "repairs" it. After a
power cut **the system in that partition does not start until it is put back**: start from the stick, open
**Install Helox**, where the partition says that its change was interrupted, and press **Put it back as it
was**. `installer/src/saved.rs` puts every block back, the mark last, and may itself be stopped and begun
again. A file system with errors is refused, and **Repair** runs the same `e2fsck` Linux would. A file system
with clusters (`bigalloc`) is refused. Checked by `installer/tests/ext.rs`, by `vmtest/ext4-linux.sh` (an ext4
made and used by Linux's kernel, made smaller with the power cut at places all along the move and again while
it is put back, then judged by Linux: each time every file as it was), and from the app in a VM. Not done on a
real machine yet.

What is written when there is free space already, and nothing else: the partition table (one entry added, when a partition is made), the
new partition, one new folder with two files in the EFI partition, and in the firmware the entry, the boot order with it at
the end, and the choice for the next start (the variables `Boot####`, `BootOrder` and `BootNext`). `installer/` is the program (`helox-install`); the
session's root script runs it when the app asks. It also runs on Linux against an image file, which is how
it is checked: on a test disk with another system's boot files, two ext4 partitions with files and free
space, after an installation made from the app in a VM, every byte outside those three places was the
same as before, both ext4 file systems were sound with their files unchanged, the other system's loader
was identical, and the machine then started Helox from the firmware's "Helox" entry without the stick.

On a real machine (a Beelink SER9, AMI firmware, beside Fedora on an NVMe disk, 31 GB freed from its
btrfs partition with GParted beforehand) it went as in the VM: the partition made, the system copied in
about ten seconds, the other system untouched, and after one more start from the stick the firmware had
its "Helox" entry, at the end of the boot order, and started Helox from the disk. (That was when only the
stick's boot loader could make the entry. The entry made by the running system was then confirmed on the same machine, 2026-12-14: installed again
with the old entry and loader removed beforehand, one restart went into the Helox on the disk, and the next
into Fedora.)
Firmware differs between makers in how it keeps boot entries;
if "Helox" does not show in the boot menu, the firmware's own "boot from file" (in its setup
or boot menu) can start `\EFI\helox\bootx64.efi` directly. To remove Helox again: delete its partition
and the `EFI/helox` folder of the EFI partition from the other system, and the "Helox" entry with
`efibootmgr` (`sudo efibootmgr` lists the entries, `sudo efibootmgr -b NNNN -B` deletes one).

### Updating an installed Helox

An installed Helox updates itself from Helox's own releases: Settings, "Updates", "Check for updates"
says which release is out and how many packages are to be downloaded, "Update" installs them, and "Restart" runs
the new system. From a terminal: `helox-update check`, then `sudo helox-update apply`. A system started
from the USB stick has nothing to update; it says so.

What happens underneath: `/etc/pkg.d/10_helox` names Helox's package server,
`https://helox-os.dev/pkg`, which leads to the files of Helox's latest release on GitHub. Every
release carries the packages its image was made of, signed with Helox's key (the release workflow keeps
it as a secret; its public half is `config/helox-pkg-key.pub.toml`), with their list (`repo.toml`) and a
note of which release it is (`helox-release.toml`). `helox-update` compares that list with what pkg has
installed (`/etc/pkg/packages.toml`), installs what differs and what is new with `pkg install`, the kernel and
the drivers included, looks whether all of it is there (`pkg` says nothing of a failure in its status), and
writes the new release into `/etc/helox-release`. New is a package `helox-release.toml` names that this
system was never given (`/var/lib/helox/packages`). The boot loader in the EFI partition is not updated
this way; the update says when a release has a newer one.

The files that the image's list (`config/my-webdesk.toml` and the Redox lists it includes) puts in place
belong to no package. `build-image.sh` gives the `webdesk` package a copy of each, but for those that are the
machine's own (name, network, zone, keyboard, channel), and `helox-update settle` puts them in place: at the
end of an update, and at each start, for systems updated by a `helox-update` from before this. A file changed
on the system is left alone until a release brings another, and is then kept in `/var/lib/helox/replaced`.
To add such a file, add it to `config/my-webdesk.toml` and nothing else. Tests: `vmtest/updater.py`.

Two channels: an installed system takes the releases made everyone's (`stable`, the default), or every
new one as soon as it is built (`testing`), to try it on a real installation before anyone else gets it:
`sudo helox-update channel testing`, and `sudo helox-update channel stable` to go back. A new release is a
pre-release until the workflow Promote (`.github/workflows/promote.yml`, run by hand with its tag) makes it
the latest, which is when the stable channel and `make-stick.sh` get it.

Plain `pkg` asks Helox's server first too, so `pkg update` moves the system the same way, and a program
only Redox has (`pkg install nano`) still comes from Redox's server. The packages Helox patches stay held
back from plain pkg (`/etc/pkg/hold`): if Helox's server did not answer, pkg would go on to Redox's own
list, whose packages of those names lack Helox's changes. helox-update asks Helox's server first and lets
them through only then.

## The wireless network

Redox has no wireless networking. Helox has a first one, for one card: the Intel Wi-Fi 6 AX200.

- **The driver** is `wifi/iwlwifid`, in Rust, after OpenBSD's `iwx(4)`: it loads the card's firmware
  (`firmware/iwlwifi-cc-a0-77.ucode`, Intel's, with its licence beside it; installed to
  `/usr/lib/firmware/`), scans, joins a network and carries Ethernet frames for the network stack as
  `network.<card>_iwlwifi`, which the stack names `wlan0`. With it go `wifi/wpa` (the WPA2 key handshake,
  with its own SHA-1, HMAC, PBKDF2 and AES: no outside code) and `wifi/ieee80211` (the frames). The three
  are built inside Redox's base package: `build-image.sh` copies them in and `recipe/base/wifi-crates.patch`
  names them there. `cargo test` runs on the host in `wifi/wpa`, `wifi/ieee80211` and
  `wifi/iwlwifid/hosttest`.
- **What it can do:** open networks and WPA2 with a passphrase (CCMP), on 2.4 and 5 GHz, at the plain
  802.11a/g rates: about 12 Mb/s measured on the real card. Not yet: the faster modes (HT, VHT, HE), WPA3,
  WPA1/TKIP, hidden networks, roaming between access points, power saving.
- **The driver's own files**, in the scheme `wifi`: `status` (`state=idle|scanning|connecting|connected|failed`,
  the network, the signal, the reason of a failure), `networks` (a line a network heard: address, signal,
  channel, `open`, `wpa2` or `unsupported`, the name in hexadecimal), both for anyone to read, and
  `control`, for root to write: `scan`, `connect NAME-HEX [PASSPHRASE-HEX]`, `disconnect`.
- **Choosing a network** is in Settings. The desktop asks the session's root script, which keeps the
  choice in `/etc/webdesk/wifi` (root's alone: the passphrase is in it) and tells the driver.
  `helox-net`, root's too and started with the system, joins that network again whenever the card is
  idle, and asks for an address (`dhcpd wlan0`) once it is on.
- **Cable and wireless:** only one of the two has an address at a time (two interfaces on the same
  network confuse Redox's stack), and the cable comes first. `helox-net` reads the cable's link from its
  driver (`/scheme/network.<card>/link`): a cable that is out for six seconds gives its address back
  (`/scheme/netcfg/ifaces/eth0/addr/drop`), and the wireless card, when it is on a network, is given one;
  when the cable comes back, the wireless card gives its address back and the cable is asked again. A
  wired driver that cannot tell its link (`unknown`) keeps the old way: the wireless card gets an address
  only when the system started without a cable.

## Test a driver on a real card of this machine

A PCI card can be handed to a VM while Linux goes on using the machine's other cards, so a driver for
it is tried with the serial console at hand and no restart. The card must be alone in its IOMMU group
(`ls /sys/bus/pci/devices/0000:63:00.0/iommu_group/devices`), and QEMU must be allowed to lock the
VM's memory:

```bash
sudo prlimit --pid $$ --memlock=unlimited:unlimited      # the shell that will start the VM
sudo vmtest/pci-to-vm.sh take 0000:63:00.0               # Linux lets go of the card
NET="-nic none -device vfio-pci,host=0000:63:00.0,x-no-mmap=on" vmtest/boot.sh
sudo vmtest/pci-to-vm.sh give 0000:63:00.0               # afterwards: Linux's driver takes it back
```

`x-no-mmap=on` is needed: Redox's PCI daemon measures a 64-bit region with the card still decoding it,
which for a moment puts the region at an address beyond what KVM can map, and QEMU ends. After
`make r.base` in `redox/` (seconds, from the edited source tree), the new programs can be fetched into
a VM that has the emulated card and the VM started again on the real one with `KEEP=1`.

A USB controller is handed over the same way, with everything plugged into it (`lsusb -t` and
`readlink /sys/bus/usb/devices/usb3` tell which controller a keyboard is on). If that is the keyboard
and mouse in use, Linux has neither meanwhile, so the give-back has to be timed in the same command:
`sudo sh -c 'vmtest/pci-to-vm.sh take 0000:66:00.0 && sleep 780; kill "$(cat qemu.pid)"; sleep 5;
vmtest/pci-to-vm.sh give 0000:66:00.0'`, with the VM started by a script that was already waiting for
the card. That is how the driver-start hang of 2026-12-04 was caught, which no emulated device showed.
