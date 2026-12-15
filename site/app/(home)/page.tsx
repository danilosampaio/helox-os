import { ArrowRight, Bug, Cpu, Download, Globe, HardDrive, Layers, Monitor, Wifi } from 'lucide-react';
import Image from 'next/image';
import Link from 'next/link';
import type { ReactNode } from 'react';
import { CopyCommand } from '@/components/landing/copy-command';
import { Gallery, type Shot } from '@/components/landing/gallery';
import { gitConfig } from '@/lib/shared';

const repo = `https://github.com/${gitConfig.user}/${gitConfig.repo}`;
const stick = `curl --proto '=https' --tlsv1.2 -fsSL https://raw.githubusercontent.com/${gitConfig.user}/${gitConfig.repo}/main/make-stick.sh | bash`;

const shots: Shot[] = [
  { id: 'windows', label: 'Windows', src: '/shots/windows.webp', alt: 'COSMIC Files open over the Helox desktop', caption: 'COSMIC Files, Terminal and Text Editor run as native windows of Redox, in Helox colours.' },
  { id: 'firefox', label: 'Firefox', src: '/shots/firefox.webp', alt: 'Firefox showing a Wikipedia page on Helox', caption: 'Firefox, built for Helox with sound, in a Wayland host of its own.' },
  { id: 'alttab', label: 'Alt+Tab', src: '/shots/alttab.webp', alt: 'Windows shown as a stack of cyan holograms', caption: 'Alt+Tab: the open windows as a stack of holograms going into depth.' },
  { id: 'signin', label: 'Sign-in', src: '/shots/signin.webp', alt: 'The sign-in screen: a name field over the landscape', caption: 'The sign-in screen, a web page like the rest of the desktop.' },
];

const features: { icon: ReactNode; title: string; text: string }[] = [
  { icon: <Monitor />, title: 'A desktop made of web pages', text: 'The strip, the dock, Settings, the System monitor and the installer are web pages in one full-screen WebKit view, with a service bridge that reaches the system for them.' },
  { icon: <Globe />, title: 'Firefox, with sound', text: 'Redox’s port of Firefox, built here with an output for sound and run through a small Wayland host, since Redox’s window system does not speak Wayland. YouTube plays.' },
  { icon: <HardDrive />, title: 'Installs beside your system', text: 'From the live USB stick onto a partition of its own, next to Linux or Windows, with its own boot entry. The installer can make room by shrinking a btrfs partition.' },
  { icon: <Wifi />, title: 'Wi-Fi and cable', text: 'A driver of its own for the Intel AX200, with WPA2, and one for the Realtek RTL8125. The network panel lists networks, joins and leaves them.' },
  { icon: <Cpu />, title: 'Made to run on a real PC', text: 'NVMe, USB keyboards, mice and sticks, sound, shutdown and restart, all tried on real hardware, and a record of each session kept on the stick to find what went wrong.' },
  { icon: <Bug />, title: 'Every change to Redox, explained', text: 'Each defect found and mended in Redox has a page: what was seen, where in Redox’s code it came from, the change, and the test that keeps it mended.' },
];

const costs: [string, string, string][] = [
  ['From power-on to the sign-in screen', '2.5 s', '13.2 s'],
  ['From signing in to the desktop', 'under 1 s', '11.2 s'],
  ['Memory in use at the desktop', '299 MB', '1146 MB'],
  ['The system on its disk', '382 MB', '1256 MB'],
];

export default function HomePage() {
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
          <div className="overflow-hidden rounded-xl border bg-black shadow-2xl shadow-helox/20">
            <Image src="/shots/desktop.webp" alt="The Helox desktop" width={1920} height={1080} priority className="h-auto w-full" />
          </div>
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

      {/* Gallery */}
      <section className="border-b bg-fd-muted/20">
        <div className="mx-auto max-w-6xl px-6 py-20">
          <h2 className="mb-8 text-center text-3xl font-semibold tracking-tight">See it running</h2>
          <Gallery shots={shots} />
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
              ['29', 'improvements to Redox'],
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
      <section>
        <div className="mx-auto flex max-w-3xl flex-col gap-5 px-6 py-20">
          <h2 className="text-center text-3xl font-semibold tracking-tight">Try it from a USB stick</h2>
          <p className="text-center text-fd-muted-foreground">
            On Linux, this finds the stick, asks before it erases anything, writes the live image and reads it back to
            check. Then start the PC from the stick.
          </p>
          <CopyCommand command={stick} />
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
