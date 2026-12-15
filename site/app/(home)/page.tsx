import { highlight } from 'fumadocs-core/highlight';
import { ArrowRight, Bug, Cpu, Download, Globe, HardDrive, Layers, Monitor, Wifi } from 'lucide-react';
import Link from 'next/link';
import type { ReactNode } from 'react';
import { CopyCommand } from '@/components/landing/copy-command';
import { type Scene, Tour } from '@/components/landing/tour';
import { SystemMap } from '@/components/scenes/system-map';
import { gitConfig } from '@/lib/shared';

const repo = `https://github.com/${gitConfig.user}/${gitConfig.repo}`;
const stick = `curl --proto '=https' --tlsv1.2 -fsSL \\
https://raw.githubusercontent.com/${gitConfig.user}/${gitConfig.repo}/main/make-stick.sh \\
| bash`;

const scenes: Scene[] = [
  { id: 'desktop', label: 'Desktop', still: '/shots/desktop.webp', alt: 'The Helox desktop: a strip at the top, a clock and gauges at the right, a dock at the bottom, over a landscape at night', caption: 'The desktop: a strip with the open windows, the machine’s gauges, and a dock over a cloth of light. All of it is a web page.' },
  { id: 'start', label: 'Starting', still: '/shots/start.webp', video: '/shots/start', alt: 'Helox starting: the moon comes out of an eclipse as the system loads, then the sign-in screen and the desktop', caption: 'From power-on: the moon comes out of an eclipse as the system loads, and becomes the moon of the sign-in screen and of the desktop.' },
  { id: 'windows', label: 'Windows', still: '/shots/windows.webp', video: '/shots/windows', alt: 'Files found by typing its name and opened, then the System monitor, each moved to its place', caption: 'Alt+Space finds an app by its name. COSMIC Files, Terminal and Text Editor are native programs in Helox’s colours.' },
  { id: 'firefox', label: 'Firefox', still: '/shots/firefox.webp', video: '/shots/firefox', alt: 'Firefox opening and scrolling a Wikipedia page', caption: 'Firefox, built for Helox, with sound, in a small Wayland host of its own. YouTube plays.' },
  { id: 'packages', label: 'Packages', still: '/shots/packages.webp', video: '/shots/packages', alt: 'A terminal where pkg installs htop, which then runs', caption: 'pkg installs programs from Redox’s package server: here htop, installed and running.' },
  { id: 'alttab', label: 'Alt+Tab', still: '/shots/alttab.webp', video: '/shots/alttab', alt: 'The open windows as a stack of cyan holograms, going round', caption: 'Alt+Tab: the open windows as a stack of holograms going into depth.' },
  { id: 'install', label: 'Installing', still: '/shots/install.webp', video: '/shots/install', alt: 'The installer making a Linux partition smaller and offering the space it freed', caption: 'The installer makes room beside Linux by making its partition smaller, with all its files, and puts Helox there.' },
];

const features: { icon: ReactNode; title: string; text: string }[] = [
  { icon: <Monitor />, title: 'A desktop made of web pages', text: 'The strip, the dock, Settings, the System monitor and the installer are web pages in one full-screen WebKit view, with a service bridge that reaches the system for them.' },
  { icon: <Globe />, title: 'Firefox, with sound', text: 'Redox’s port of Firefox, built here with an output for sound and run through a small Wayland host, since Redox’s window system does not speak Wayland. YouTube plays.' },
  { icon: <HardDrive />, title: 'Installs beside your system', text: 'From the live USB stick onto a partition of its own, next to Linux or Windows, with its own boot entry. The installer can make room by making a Linux partition smaller, btrfs or ext4.' },
  { icon: <Wifi />, title: 'Wi-Fi and cable', text: 'A driver of its own for the Intel AX200, with WPA2, and one for the Realtek RTL8125. The network panel lists networks, joins and leaves them.' },
  { icon: <Cpu />, title: 'Made to run on a real PC', text: 'NVMe, USB keyboards, mice and sticks, sound, shutdown and restart, all tried on real hardware, and a record of each session kept on the stick to find what went wrong.' },
  { icon: <Bug />, title: 'Every change to Redox, explained', text: 'Each defect found and mended in Redox has a page: what was seen, where in Redox’s code it came from, the change, and the test that keeps it mended.' },
];

const costs: [string, string, string][] = [
  ['From power-on to the sign-in screen', '2.6 s', '10.6 s'],
  ['From signing in to the desktop', 'under 1 s', '5.1 s'],
  ['Memory in use at the desktop', '299 MB', '1452 MB'],
  ['The system on its disk', '382 MB', '1284 MB'],
];

export default async function HomePage() {
  const coloured = await highlight(stick, {
    lang: 'bash',
    themes: { light: 'light-plus', dark: 'dark-plus' },
    defaultColor: false,
    components: { pre: ({ children }) => <>{children}</> },
  });
  return (
    <main className="flex flex-1 flex-col">
      {/* Hero */}
      <section className="relative overflow-hidden border-b">
        <div aria-hidden className="pointer-events-none absolute inset-x-0 top-0 h-[480px] bg-[radial-gradient(ellipse_at_top,var(--color-helox)_0%,transparent_60%)] opacity-15" />
        <div className="relative mx-auto flex max-w-6xl flex-col items-center gap-6 px-6 pb-12 pt-20 text-center md:pt-28">
          <Link href="/docs" className="inline-flex items-center gap-2 rounded-full border bg-fd-background/60 px-3 py-1 text-xs font-medium text-fd-muted-foreground backdrop-blur hover:text-fd-foreground">
            <span className="size-1.5 rounded-full bg-helox" />
            Built on Redox OS, written in Rust
            <ArrowRight className="size-3" />
          </Link>
          <h1 className="max-w-3xl text-balance text-4xl font-semibold tracking-tight md:text-6xl">
            An operating system with a desktop made of web pages
          </h1>
          <p className="max-w-2xl text-balance text-lg text-fd-muted-foreground">
            Helox OS is Redox OS with a desktop of its own, Firefox, and the work it took to run on a real PC: drivers,
            an installer, and dozens of fixes to Redox, each one documented.
          </p>
          <div className="flex flex-wrap justify-center gap-3">
            <a href={`${repo}/releases/tag/live`} className="inline-flex items-center gap-2 rounded-md bg-fd-primary px-4 py-2.5 text-sm font-medium text-fd-primary-foreground transition-opacity hover:opacity-90">
              <Download className="size-4" />
              Download the live image
            </a>
            <Link href="/docs" className="inline-flex items-center gap-2 rounded-md border bg-fd-background px-4 py-2.5 text-sm font-medium transition-colors hover:bg-fd-accent">
              Read the documentation
            </Link>
          </div>
        </div>
        <div className="relative mx-auto max-w-6xl px-6 pb-20">
          <Tour scenes={scenes} />
          <p className="mt-3 text-center text-xs text-fd-muted-foreground">Recorded in a virtual machine, with the waits shortened.</p>
        </div>
      </section>

      {/* Features */}
      <section className="border-b">
        <div className="mx-auto max-w-6xl px-6 py-20">
          <h2 className="text-center text-3xl font-semibold tracking-tight">What Helox adds to Redox</h2>
          <p className="mx-auto mt-3 max-w-2xl text-center text-fd-muted-foreground">
            Redox is a microkernel operating system written in Rust. Helox keeps it, and builds on it what a desktop on a
            real machine needs.
          </p>
          <div className="mt-12 grid gap-px overflow-hidden rounded-xl border bg-fd-border sm:grid-cols-2 lg:grid-cols-3">
            {features.map((feature) => (
              <div key={feature.title} className="flex flex-col gap-3 bg-fd-background p-6">
                <div className="flex size-9 items-center justify-center rounded-md border text-helox [&_svg]:size-4.5">{feature.icon}</div>
                <h3 className="font-medium">{feature.title}</h3>
                <p className="text-sm leading-relaxed text-fd-muted-foreground">{feature.text}</p>
              </div>
            ))}
          </div>
        </div>
      </section>

      {/* How it fits together */}
      <section className="border-b bg-fd-muted/20">
        <div className="mx-auto max-w-4xl px-6 py-20">
          <h2 className="text-center text-3xl font-semibold tracking-tight">How it fits together</h2>
          <p className="mx-auto mt-3 max-w-2xl text-center text-fd-muted-foreground">
            From the desktop down to the kernel. Touch a part to see what it is and whom it talks to, or change to Redox
            as it comes to see what Helox puts in its place.
          </p>
          <div className="mt-6">
            <SystemMap />
          </div>
          <div className="flex justify-center">
            <Link href="/docs/architecture" className="inline-flex items-center gap-2 rounded-md border bg-fd-background px-4 py-2 text-sm font-medium transition-colors hover:bg-fd-accent">
              The architecture in detail <ArrowRight className="size-4" />
            </Link>
          </div>
        </div>
      </section>

      {/* Under the hood */}
      <section className="border-b">
        <div className="mx-auto grid max-w-6xl gap-12 px-6 py-20 lg:grid-cols-2 lg:items-center">
          <div className="flex flex-col gap-4">
            <h2 className="text-3xl font-semibold tracking-tight">What it took, written down</h2>
            <p className="text-fd-muted-foreground">
              Running a browser and a web engine on Redox, on a real machine, found defects all the way down: in the
              kernel, the C library, the file system, the drivers. Every change Helox keeps to Redox’s code is a patch,
              and every patch has a page that links to the line of Redox’s code it changes.
            </p>
            <div className="flex flex-wrap gap-3">
              <Link href="/docs/fixes" className="inline-flex items-center gap-2 rounded-md border px-4 py-2 text-sm font-medium transition-colors hover:bg-fd-accent">
                Fixes to Redox <ArrowRight className="size-4" />
              </Link>
              <Link href="/docs/improvements" className="inline-flex items-center gap-2 rounded-md border px-4 py-2 text-sm font-medium transition-colors hover:bg-fd-accent">
                Improvements <ArrowRight className="size-4" />
              </Link>
            </div>
          </div>
          <div className="grid grid-cols-3 gap-px overflow-hidden rounded-xl border bg-fd-border text-center">
            {[
              ['58', 'defects of Redox mended'],
              ['30', 'improvements to Redox'],
              ['8', 'parts of Redox changed'],
            ].map(([figure, label]) => (
              <div key={label} className="flex flex-col gap-1 bg-fd-background px-4 py-8">
                <span className="text-4xl font-semibold tracking-tight">{figure}</span>
                <span className="text-sm text-fd-muted-foreground">{label}</span>
              </div>
            ))}
            <Link href="/docs/fixes/relibc/call-once" className="col-span-3 flex items-center justify-between gap-4 bg-fd-background px-5 py-4 text-left text-sm transition-colors hover:bg-fd-accent">
              <span>
                <span className="font-medium">For example:</span>{' '}
                <span className="text-fd-muted-foreground">why WebKit stopped for ever at one start in twenty</span>
              </span>
              <ArrowRight className="size-4 shrink-0" />
            </Link>
          </div>
        </div>
      </section>

      {/* Honest numbers */}
      <section className="border-b">
        <div className="mx-auto max-w-3xl px-6 py-20">
          <div className="flex items-center gap-3">
            <Layers className="size-5 text-helox" />
            <h2 className="text-2xl font-semibold tracking-tight">The price of a web desktop</h2>
          </div>
          <p className="mt-3 text-fd-muted-foreground">
            The web engine that draws the desktop runs in software. Both systems in the same virtual machine (4
            processors, 4 GB, 1920×1080):
          </p>
          <div className="mt-6 overflow-hidden rounded-xl border">
            <table className="w-full text-sm">
              <thead className="bg-fd-muted/50 text-left">
                <tr>
                  <th className="px-4 py-2.5 font-medium" />
                  <th className="px-4 py-2.5 font-medium">Redox as it comes</th>
                  <th className="px-4 py-2.5 font-medium">Helox</th>
                </tr>
              </thead>
              <tbody>
                {costs.map(([what, redox, helox]) => (
                  <tr key={what} className="border-t">
                    <td className="px-4 py-2.5 text-fd-muted-foreground">{what}</td>
                    <td className="px-4 py-2.5 tabular-nums">{redox}</td>
                    <td className="px-4 py-2.5 tabular-nums">{helox}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </section>

      {/* Get it */}
      <section id="install" className="scroll-mt-14">
        <div className="mx-auto flex max-w-3xl flex-col gap-5 px-6 py-20">
          <h2 className="text-center text-3xl font-semibold tracking-tight">Try it from a USB stick</h2>
          <p className="text-center text-fd-muted-foreground">
            On Linux, this finds the stick, asks before it erases anything, writes the live image and reads it back to
            check. Then start the PC from the stick.
          </p>
          <CopyCommand command={stick}>{coloured}</CopyCommand>
          <p className="text-center text-sm text-fd-muted-foreground">
            Early days: Helox has been tried on one machine so far, a Beelink SER9 (Ryzen AI 9 HX 370). What does not
            work yet is in{' '}
            <a href={`${repo}/blob/main/docs/known-problems/README.md`} className="underline underline-offset-4 hover:text-fd-foreground">
              known problems
            </a>
            .
          </p>
        </div>
      </section>

      <footer className="border-t">
        <div className="mx-auto flex max-w-6xl flex-col gap-2 px-6 py-8 text-sm text-fd-muted-foreground md:flex-row md:justify-between">
          <span>Helox OS, under the MIT licence. Not made or endorsed by the Redox OS nonprofit.</span>
          <a href={repo} className="hover:text-fd-foreground">
            GitHub
          </a>
        </div>
      </footer>
    </main>
  );
}
