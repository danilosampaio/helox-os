# Helox OS: Known problems

What does not work, or not well, and what is known about each.

Part of the documentation of [Helox OS](../../README.md); the other pages are listed [there](../../README.md#documentation). A section named in quotes that is not on this page is on one of them.

## Known problems

- Network adapters without a driver leave the machine without a network (the desktop itself works).
  Driven: Intel e1000 and ixgbe, Realtek RTL8139, RTL8168/8169 and, ours, RTL8125 (seen on the real card
  handed to a VM: address by DHCP, HTTPS, a 20 MB download at 0.6 to 2.3 MB/s, which is slow and not yet
  looked into), and virtio. No USB adapters. `helox-net` (root, from start-up) asks for an address on
  every interface that has none, every few seconds, so a cable plugged in later is taken up; but once one
  interface has an address the other is left without, and that does not change until a restart: two
  interfaces on one network confuse Redox's stack (it picks the source address by one rule and the way
  out by another).
- While on a wireless network the card does not look for others: after a minute and a half the list in
  Settings shows only the network it is on, and "look again" does nothing. To change networks, forget
  the present one first.
- The wireless network: an address, once given, is never asked for again (a lease that runs out is not
  renewed), and it stays after another network is chosen, until a restart; a card that stops answering
  is noticed only when something is sent; on the 2.4 GHz band one run lost 4 pings of 40.
- Mended on 2026-12-06: names that were not resolved (`curl: Could not resolve host`, Firefox's "Server
  Not Found"), about one in eight in a VM and one in two on the network Helox was first tried on. The C
  library asked the public name server the image is made with (9.9.9.9), whatever server the network
  gave by DHCP, once, and waited seven seconds; from that network 9.9.9.9 leaves half the questions
  unanswered, also when asked from Linux. See `relibc/8-name-lookup.patch` and
  `base/dhcpd-name-server-file.patch` in the table: the first alone mended it for root only.
- No WebAssembly in Firefox: it counts on reads of memory mapped without access being refused, and
  Redox's kernel lets them through (`page_flags` in its `context/memory.rs` leaves reading out). Sites
  that need it say so or fall back to JavaScript. See "Its JavaScript compilers".
- A keyboard or pointer plugged into a USB hub does not work: Redox's hub driver ends at its start
  (`usbhubd`: "Failed to open XhciClientHandle"). Plug them into the machine itself.
- No Bluetooth: Redox has neither a stack nor a driver for it, so a Bluetooth keyboard or mouse does
  nothing on Helox.
- Mended on 2026-12-06 in the C library (`recipe/relibc/`, see the table of patches): a wait with a time
  limit that never ran out, or ran out at once, in programs that count the limit from the start of the
  system (Rust's `Condvar::wait_timeout`, `park_timeout`, `recv_timeout`; shown with the C calls
  themselves, not tried again from Rust); and the process made by a `fork` in a program with several
  threads, which stood still for ever when another thread held the allocator's lock at that instant
  (the USB controller driver's own way round it, `recipe/base/xhcid-usb-starter.patch`, stays).
- The boot loader no longer offers its list of resolutions, live mode or the editing of the boot
  environment when the screen reports its own resolution. To get them back, build without
  `recipe/bootloader/quiet-boot.patch`.
- Mended on 2026-12-09 (`recipe/gtk3/unfullscreen-leaves-no-bar.patch`, see the table of patches): when
  the desktop's window appeared, a title bar reading "Web desktop" showed for a moment at the top of the
  screen. Checked in a VM only, so far.
- Mended on 2026-12-09 (`recipe/base/ptyd-foreground-signal.patch` and
  `recipe/relibc/9d-wait-runs-signal-handler.patch`): a program that fills the terminal (htop) kept the
  size the window had when it started. Checked in a VM only, so far.
- The cable network's driver (RTL8125) once took a whole processor in interrupts, from three minutes into a
  session to its end, and the processor gauge swung between 5% and 46% with nothing open (real machine,
  2026-12-09). The driver was changed so that it cannot (see `rtl8125.patch` in the table of patches) and
  now says in its report which cause it was. The session after it had none, and its counts showed the
  driver and the chip coming apart in the receive ring when the ring ran full; the ring was made four
  times as long, which has not been on the card yet.
- The buttons of a window's own bar are not all alike: Orbital's title bar (Firefox, the desktop's own
  apps) has them at the left, as the strip has; the COSMIC apps draw their own bar, with their own
  buttons at its right, which Helox does not change.
- htop shows `Load average: nan`: Redox's port of htop gives no figure there (Redox keeps no load
  average), and `pkg install htop` takes Redox's package.
- Google Search once answered a search from Firefox's address bar with its robot check and then "sign in
  to continue" (on the real machine, 2026-12-09). The same steps in a VM on the same network address got
  results every time, and so did a new Firefox profile on Linux; what set it off is not known.
- An account whose password was never set is entered with any password, as Redox's own login does; `user`
  is such an account in this image.
- With more than one processor Redox did not hold up: programs hung when they ended, and running out of
  memory stopped the machine. What was found on a VM with four processors, and what was done:
  - **Mended: a wake-up lost across a fork.** The kernel filed a wait (a futex) under the frame of the
    memory waited on; a fork leaves that frame shared copy-on-write, the parent's next write to it (the
    one that goes before a wake) moves the parent to a new frame, and the wake looked where nobody waited.
    A thread waiting since before the fork then slept for ever: any program with threads that starts
    another program, the desktop's window among them. `vmtest/futex-after-fork.c` shows it in its first
    round, **with one processor too**; with `recipe/kernel/futex-private-key.patch` 200 rounds of 200 pass.
  - **Mended: a kill lost when a program ends.** When a program's main thread ends, its other threads are
    marked to be killed and made runnable. The mark is acted on where a system call ends, from a copy each
    processor takes when it switches to a thread. A thread marked by another processor at the moment it
    was going to sleep, between blocking and switching away, found itself runnable, went back to its
    program as if woken, came round to wait again, and then slept for good; its program never finished
    ending, and whatever waited for that program waited for ever. This was the hang: four loops of
    `echo b | sort -u` side by side all stopped within 15 seconds (`sort` keeps a thread waiting for work).
    With `recipe/kernel/kill-while-blocking.patch` a thread so marked is not put to sleep: more than
    10 000 such runs went by without a stop, and `vmtest/killview.sh` (kill the desktop's window, let the
    session start it again) passed its 25 rounds.
  - **Mended: the kernel panicked when it ran out of memory.** It ends a process to free memory, and when
    that process was running on another processor an assertion of its own failed (`assertion failed:
    !self.running`, from `exit_context` in the page fault handler) and everything stopped. With
    `recipe/kernel/oom-other-processor.patch` such a process is marked instead, and ends itself within a
    moment: three programs eating memory at once were killed one after another and the rest went on.
  - **Mended from the kernel's side: a thread that aborted as it ended.** Redox's C library ends a
    thread by marking its result ready and then waking whoever joins it, through a word in the thread's
    control block. A joiner that was not yet asleep sees the mark and unmaps the block at once; the wake
    then named memory that was gone, the kernel answered with an error, and the library aborted the
    thread, in a handler that needs the same block (an invalid opcode, then a page fault at the block's
    address, 5 times in 19 000 threads of `vmtest/thread-join-storm.c`, after which the program stood
    still). With `recipe/kernel/futex-wake-unmapped.patch` such a wake is no error: 20 000 threads made
    and joined with no fault. The library still frees the block too early; nothing else was seen to
    trip on it.
  - **Not mended: the kernel loses memory for every thread that ends.** About 77 KB each, never given
    back, not even when the program is gone: 34 000 threads made and joined took 2.6 GB and the machine
    ran out. A run of `sort`, which has threads, costs about 80 KB; a program of one thread about 4 KB.
    It is so with one processor and without our patches too. Not found yet.

  The kernel is built for all processors again (`recipe/kernel/one-processor.patch` is gone). To build it
  for one, comment `"multi_core"` and `"numa"` out of the default features in the kernel's `Cargo.toml`.
- Redox's process manager could die of an interrupted read (`panicked at src/procmgr.rs:102:40: failed to
  get next event: Interrupted system call` on the serial console, three times in one test run), after which
  nothing could start a process. `recipe/base/procmgr-eintr.patch` makes it wait again. The panic could not
  be provoked on purpose afterwards, with or without the patch, so the patch is backed by reading the code
  and not by a test; it does not cure the hangs above.
- Sound works on the Beelink (2026-12-09): the driver takes the machine's speaker by the path Linux
  uses (pin 0x15, mixer 0x0d, converter 0x03), the strip has its volume button, and a YouTube video
  played with its sound in Firefox. Without a sound card the sound service aborts at start, which is the
  `audiod` fault in the boot log of a VM that has none, and the strip has no volume button; Firefox then
  plays a video at its speed, silent.
- The memory the System monitor shows for each process is what Redox says it has set aside, which for the
  engine's processes is more than the machine has.
- Mended on 2026-12-14: the page of the sign-in screen (or of the desktop) now and then was read and never
  loaded, at one start in twenty (one in seven to ten right after the system's own start). It was not a
  wake-up lost, as was long thought, but a deadlock of C++'s `std::call_once` (see
  `relibc/9f-call-once-lock.patch` in `docs/redox/README.md`): 7 in 150 starts before, none in 340 after.
  The window program that ends by itself when its page does not load, and is started again, stays
  (`recipe/webdesk/webdesk-view.c`, `end_without_page`).
- Two more things were each seen once in a VM on that day, before that was mended, and may have had the same
  cause: a desktop without its link to the system (no gauges, a dock that did not answer), and a desktop's
  page that stopped at a click on the browser's icon. In 45 sign-ins after it, each with its gauges looked
  at and an app opened from the dock, neither came.
- Installing was done on one real machine only (a Beelink SER9, beside Fedora on an NVMe disk; see
  "Install Helox beside another system"). Other firmware may keep boot entries differently. Not done: a
  machine that starts by BIOS, and making another system's NTFS partition smaller (btrfs and ext4 are, tried in a VM only).
- The screen's resolution cannot be chosen: it is the one the boot loader takes from the screen itself.
- Time zone, language and (for the pages) keyboard layout set in Settings hold from the next sign-in.
- A site installed as an app in Firefox now and then opens an empty window that never loads (2 openings in some 70,
  in a VM). Closed and opened again, it loads. Not found yet: both times it was the app's first opening after it was
  installed, but 16 more such openings went well, and it was never seen in the browser's own windows.
- A window closed with unsaved text in the editor closes without asking.
- Programs that wait on sockets with `poll` can hang: Python did, with a time-out set on a socket (seen
  before the network stack's clock was mended, not tried since). A Python program that starts a thread
  dies there ("missing address", illegal instruction). Checks inside the guest are better written with
  plain blocking calls and one thread.
- Starting a fourth or fifth copy of WebKit in a 4 GB guest runs it out of memory. Since the session is
  `user`'s, the kernel then kills the newest process (`OUT OF MEMORY! Killing PID` on the serial console)
  and the rest goes on. A second copy costs about 0.9 GB.
- A session with only the web desktop uses about 1.4 GB of memory, against about 200 MB for Redox
  idle. The cost is the engine's: it was the same before and after the desktop moved to React, and
  with no window or three windows open.
- WebGL: `getContext("webgl")` gives nothing. It is compiled into Redox's WebKit, and Mesa's software
  renderer loads in the web process; what refuses is WebKit's copy of ANGLE, whose Redox port left three
  Linux-only conditions in `Display.cpp` (lines 471, 2142, 2189 of ANGLE's `src/libANGLE/`). Adding Redox
  to them means building WebKit ourselves: 2.5 to 4 hours and 10 to 20 GB by estimate, with jobs limited
  to four so that it does not take the machine's memory. Not tried.
- Service Workers work, but only for a page served from `http://127.0.0.1` (seen: registered, in control,
  answering a fetch). The desktop is opened from a file, where
  no engine allows them; serving it from the loopback address would change how the token reaches it.
- No `backdrop-filter` and no perspective in CSS 3D transforms: Redox's WebKit has accelerated compositing
  switched off.
