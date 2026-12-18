// Firefox as Helox starts it: what a person finds different from Firefox elsewhere, and why.
// Installed as /usr/lib/firefox/browser/defaults/preferences/helox.js, where Firefox reads the settings
// of whoever packaged it, after its own (in defaults/pref beside the program they are read before the
// browser's own, which then win); a person's own settings (about:config) still win over these.

// The window's title bar and its buttons are Orbital's, like every window's on Helox: Firefox draws none.
pref("browser.tabs.inTitlebar", 0);

// Few processes. Each one Firefox adds is a second copy of its engine in memory and one more start of
// a program, which is slow on Redox; with its usual number a machine with 4 GB ran out of memory.
pref("dom.ipc.processCount", 1);
pref("dom.ipc.processCount.webIsolated", 1);
pref("dom.ipc.processPrelaunch.enabled", false);
pref("dom.ipc.keepProcessesAlive.privilegedabout", 0);
pref("fission.autostart", false);
pref("browser.tabs.remote.separatePrivilegedContentProcess", false);
pref("browser.tabs.remote.separatePrivilegedMozillaWebContentProcess", false);
pref("extensions.webextensions.remote", false);
pref("network.process.enabled", false);
pref("media.rdd-process.enabled", false);
pref("media.utility-process.enabled", false);
pref("layers.gpu-process.enabled", false);
// Sound is decoded in the page's process, then: Firefox only does that outside the process it has for
// it (off, above) when told it may, and without a decoder for sound it says it can play no video at all
// (YouTube: "Your browser can't play this video").
pref("media.allow-audio-non-utility", true);
// Sound is played from the page's process too, straight into the library that takes it to Redox's mixer
// (libpulse-helox.c): Firefox would otherwise hand it to its main process through a service of its own.
pref("media.cubeb.sandbox", false);

// No gfx.webrender.software: Firefox draws pages with the graphics card when Mesa gives it one that draws
// (in a VM with virtio-gpu, through webdesk-wayland, see docs/firefox), and with the processor otherwise,
// which on a PC is always so far: Helox has no driver for its card yet.

// The JavaScript of a page may go 768 KB deep. Firefox takes 1 MB where it does not know the system, and that is
// all the stack Redox gives a program: a function calling itself for ever ended the page's process, where it
// should only have been told that it went too deep.
pref("javascript.options.main_thread_stack_quota_cap", 786432);

// No WebAssembly: it counts on the system to stop a program that reads memory it was given no right to, and Redox's
// kernel only stops one that writes to it or runs it.
pref("javascript.options.wasm", false);

// No reading aloud: there is no speech service here, and Firefox would say so in a bar on every page
// that can ask for it.
pref("media.webspeech.synth.enabled", false);

// It starts on an empty page, and does not offer to bring back the windows of a session that Helox
// ended for it (shutting down ends programs without asking).
pref("browser.startup.page", 0);
pref("browser.startup.homepage", "about:blank");
pref("browser.newtabpage.enabled", false);
pref("browser.aboutwelcome.enabled", false);
pref("browser.sessionstore.resume_from_crash", false);
pref("browser.shell.checkDefaultBrowser", false);

// It is updated with the system, as a package, not by itself.
pref("app.update.enabled", false);
pref("app.update.auto", false);
pref("extensions.update.enabled", false);
pref("browser.search.update", false);

// Nothing is sent to Mozilla about how it is used, and it fetches no experiments or sponsored content.
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("datareporting.healthreport.uploadEnabled", false);
pref("toolkit.telemetry.enabled", false);
pref("toolkit.telemetry.unified", false);
pref("app.normandy.enabled", false);
pref("app.shield.optoutstudies.enabled", false);
pref("browser.topsites.contile.enabled", false);
pref("browser.ml.enable", false);
pref("network.captive-portal-service.enabled", false);
pref("network.connectivity-service.enabled", false);

// Sites can be installed as apps (the button at the right of the address). Firefox has this for Linux since
// version 150 and keeps it off there for now. The dock shows what is installed, and each has a window of its own
// (wayland/).
pref("browser.taskbarTabs.enabled", true);
