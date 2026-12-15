'use client';

import { Check, MousePointer2, RotateCw, Usb } from 'lucide-react';
import { motion } from 'motion/react';
import { type Moment, Region, Stage } from './stage';

const moments: Moment[] = [
  { who: 'You', say: 'open Install Helox, in the dock.', note: 'It is there only when the system runs from the stick.' },
  { who: 'Install Helox', say: 'lists the disks, their partitions and the free space.' },
  { who: 'You', say: 'press Make smaller, if there is no free space.', note: 'On a partition of Linux, btrfs or ext4. Windows makes its own smaller.' },
  { who: 'The disk', say: 'the other system’s partition ends earlier, with all its files.', note: 'It can be undone until something is installed there.', good: true },
  { who: 'You', say: 'press Install here, and say how many GB.' },
  { who: 'The disk', say: 'gets a new partition, with the running system copied into it.' },
  { who: 'The disk', say: 'gets a boot loader of Helox’s own, beside the others.' },
  { who: 'Install Helox', say: 'adds “Helox” to the firmware’s boot list, at the end.', note: 'The other system still starts by itself.' },
  { who: 'You', say: 'press Restart now, and take the stick out.', good: true },
];

const DISK = { x: 36, y: 322, width: 748, height: 62 };
const EFI = 62;
const OTHER = DISK.width - EFI;
const ROOM = 220;

/** From the stick to the disk: what is on the screen, on the disk and in the firmware's list at each moment. */
export function Installing() {
  return (
    <Stage title="From the stick to the disk" moments={moments} height={408}>
      {(at) => {
        const room = at >= 3;
        const copied = at >= 5;
        const out = at >= 8;
        const other = room ? OTHER - ROOM : OTHER;
        const pointer = [{ x: 316, y: 200 }, { x: 400, y: 150 }, { x: 395, y: 104 }, { x: 420, y: 150 }, { x: 395, y: 140 }, { x: 430, y: 190 }, { x: 430, y: 190 }, { x: 430, y: 190 }, { x: 268, y: 179 }][at];
        const pressed = [0, 2, 4, 8].includes(at);
        return (
          <>
            {/* The stick, plugged in until the end. */}
            <motion.g initial={false} animate={{ x: out ? -44 : 0, opacity: out ? 0.35 : 1 }}>
              <rect x={46} y={102} width={96} height={48} rx={9} strokeWidth={2} className="fill-fd-background stroke-helox" />
              <rect x={142} y={113} width={26} height={26} rx={2} strokeWidth={2} className="fill-fd-muted stroke-fd-muted-foreground" />
              <Usb x={56} y={116} width={20} height={20} className="text-helox" />
              <text x={82} y={131} fontSize={13} fontWeight={600} className="fill-fd-foreground">Helox</text>
            </motion.g>
            <text x={94} y={172} textAnchor="middle" fontSize={12} className="fill-fd-muted-foreground">the stick</text>

            {/* The screen of the machine. */}
            <rect x={178} y={20} width={300} height={216} rx={13} strokeWidth={2} className="fill-[#030b10] stroke-fd-muted-foreground/60" />
            <path d="M 300 236 v 18 h 56 v -18 M 280 256 h 96" className="fill-none stroke-fd-muted-foreground/60" strokeWidth={2} />
            <circle cx={424} cy={58} r={13} fill="#b9c4c8" opacity={0.8} />
            <path d="M 180 172 L 226 136 L 270 156 L 330 130 L 396 162 L 440 140 L 476 158 V 208 H 180 Z" fill="#0d3040" opacity={0.75} />
            <path d="M 180 210 H 476" className="stroke-helox/50" />
            {Array.from({ length: 6 }, (_, i) => (
              <circle key={i} cx={278 + i * 20} cy={222} r={7} strokeWidth={i === 2 ? 2 : 1.2} className={i === 2 ? 'fill-helox/60 stroke-helox' : 'fill-helox/15 stroke-helox/60'} />
            ))}
            <motion.g initial={false} animate={{ opacity: at >= 1 ? 1 : 0, scale: at >= 1 ? 1 : 0.2 }} style={{ transformOrigin: '318px 222px' }} transition={{ duration: 0.45 }}>
              <rect x={206} y={38} width={244} height={158} rx={7} className="fill-[#02080c] stroke-helox/60" strokeWidth={1.5} />
              <path d="M 206 56 h 244" className="stroke-helox/40" />
              <text x={216} y={51} fontSize={10.5} fontWeight={600} className="fill-helox">Install Helox</text>
              <Row y={82} size="600 MB" name="boot partition" />
              <Row y={106} size={room ? '447 GB' : '511 GB'} name="linux" button={room ? undefined : 'Make smaller'} hot={at === 2} />
              {room && !copied && <Row y={142} size="64 GB" name="free space" button="Install here" hot={at === 4} bright />}
              {copied && <Row y={142} size="64 GB" name="Helox" bright />}
              {copied && !out && (
                <g>
                  <rect x={216} y={164} width={222} height={7} rx={3.5} className="fill-helox/15" />
                  <motion.rect x={216} y={164} height={7} rx={3.5} className="fill-helox" initial={{ width: 0 }} animate={{ width: [150, 190, 222][at - 5] }} transition={{ duration: at === 5 ? 2.6 : 0.8 }} />
                  <text x={216} y={187} fontSize={10} className="fill-white/70">{['copying the system', 'the boot loader', 'the boot list'][at - 5]}</text>
                </g>
              )}
              {out && (
                <g>
                  <rect x={216} y={164} width={98} height={22} rx={5} className="fill-helox" />
                  <RotateCw x={223} y={169} width={12} height={12} className="text-black" />
                  <text x={240} y={179} fontSize={10.5} fontWeight={600} fill="#000">Restart now</text>
                </g>
              )}
            </motion.g>
            <motion.g initial={false} animate={{ x: pointer.x, y: pointer.y }} transition={{ duration: 0.6 }}>
              {pressed && <motion.circle key={at} r={4} className="fill-none stroke-helox" strokeWidth={2} initial={{ r: 4, opacity: 0 }} animate={{ r: 20, opacity: [0, 1, 0] }} transition={{ duration: 0.8, delay: 0.6, repeat: Infinity, repeatDelay: 0.9 }} />}
              <MousePointer2 x={-2} y={-2} width={17} height={17} className="fill-white text-black" strokeWidth={1.2} />
            </motion.g>

            {/* The firmware's list. */}
            <Region x={536} y={20} width={248} height={150} name="The firmware’s boot list">
              <BootEntry y={60} number={1} name="The other system" first />
              <motion.g initial={false} animate={{ opacity: at >= 7 ? 1 : 0, x: at >= 7 ? 0 : 40 }}>
                <BootEntry y={108} number={2} name="Helox" fresh />
              </motion.g>
            </Region>

            {/* The disk, whole. */}
            <text x={DISK.x} y={DISK.y - 14} fontSize={13} fontWeight={600} className="fill-fd-foreground">The disk</text>
            <rect x={DISK.x - 5} y={DISK.y - 5} width={DISK.width + 10} height={DISK.height + 10} rx={13} className="fill-fd-background stroke-fd-border" strokeWidth={1.5} />
            <motion.g initial={false} animate={{ opacity: room ? 1 : 0 }}>
              <rect x={DISK.x + EFI + OTHER - ROOM + 4} y={DISK.y} width={ROOM - 4} height={DISK.height} rx={8} strokeDasharray="5 5" strokeWidth={1.5} className="fill-none stroke-helox/70" />
              {!copied && <text x={DISK.x + EFI + OTHER - ROOM / 2} y={DISK.y + 36} textAnchor="middle" fontSize={13} className="fill-helox">free: 64 GB</text>}
            </motion.g>
            <rect x={DISK.x} y={DISK.y} width={EFI - 4} height={DISK.height} rx={8} className="fill-fd-muted stroke-fd-muted-foreground/60" strokeWidth={1.5} />
            <text x={DISK.x + 29} y={DISK.y + 21} textAnchor="middle" fontSize={11} className="fill-fd-muted-foreground">boot</text>
            <circle cx={DISK.x + 19} cy={DISK.y + 41} r={6} className="fill-fd-muted-foreground/70" />
            <motion.circle cx={DISK.x + 39} cy={DISK.y + 41} r={6} className="fill-helox" initial={false} animate={{ opacity: at >= 6 ? 1 : 0, scale: at >= 6 ? 1 : 3 }} style={{ transformOrigin: `${DISK.x + 39}px ${DISK.y + 41}px` }} />
            <motion.rect x={DISK.x + EFI} y={DISK.y} height={DISK.height} rx={8} className="fill-fd-muted stroke-fd-muted-foreground/60" strokeWidth={1.5} initial={false} animate={{ width: other }} transition={{ duration: 1.4, ease: 'easeInOut' }} />
            <text x={DISK.x + EFI + 16} y={DISK.y + 26} fontSize={13} fontWeight={600} className="fill-fd-foreground">The other system</text>
            <text x={DISK.x + EFI + 16} y={DISK.y + 45} fontSize={12} className="fill-fd-muted-foreground">{room ? '447 GB' : '511 GB'}, with all its files</text>
            <motion.rect x={DISK.x + EFI + OTHER - ROOM + 4} y={DISK.y} height={DISK.height} rx={8} className="fill-helox/25 stroke-helox" strokeWidth={2} initial={false} animate={{ width: copied ? ROOM - 4 : 0, opacity: copied ? 1 : 0 }} transition={{ duration: copied ? 2.6 : 0.3 }} />
            <motion.text x={DISK.x + EFI + OTHER - ROOM / 2} y={DISK.y + 36} textAnchor="middle" fontSize={14} fontWeight={600} className="fill-fd-foreground" initial={false} animate={{ opacity: copied ? 1 : 0 }} transition={{ delay: copied ? 1.4 : 0 }}>
              Helox
            </motion.text>

            {/* The system on its way from the stick, through the machine, to its partition. */}
            {at === 5 && (
              <motion.path d={`M 168 126 C 210 280 600 200 ${DISK.x + EFI + OTHER - ROOM / 2} ${DISK.y - 6}`} fill="none" strokeWidth={6} strokeLinecap="round" strokeDasharray="0.1 22" className="stroke-helox" initial={{ strokeDashoffset: 0 }} animate={{ strokeDashoffset: -44 }} transition={{ duration: 1, repeat: Infinity, ease: 'linear' }} />
            )}
          </>
        );
      }}
    </Stage>
  );
}

function Row({ y, size, name, button, hot, bright }: { y: number; size: string; name: string; button?: string; hot?: boolean; bright?: boolean }) {
  return (
    <g fontSize={10.5}>
      {bright && <rect x={211} y={y - 14} width={234} height={22} rx={3} className="fill-helox/15" />}
      <text x={254} y={y} textAnchor="end" className="fill-white">{size}</text>
      <text x={262} y={y} className={bright ? 'fill-helox' : 'fill-white/70'}>{name}</text>
      {button && (
        <g>
          <rect x={360} y={y - 12} width={82} height={18} rx={4} className={hot || bright ? 'fill-helox' : 'fill-white/10'} />
          <text x={401} y={y + 0.5} textAnchor="middle" fontSize={10} fontWeight={600} fill={hot || bright ? '#000' : '#fff'}>{button}</text>
        </g>
      )}
    </g>
  );
}

function BootEntry({ y, number, name, first, fresh }: { y: number; number: number; name: string; first?: boolean; fresh?: boolean }) {
  return (
    <g>
      <rect x={552} y={y - 2} width={216} height={36} rx={8} strokeWidth={1.5} className={fresh ? 'fill-helox/15 stroke-helox' : 'fill-fd-muted/50 stroke-fd-border'} />
      <text x={566} y={y + 20.5} fontSize={12} className="fill-fd-muted-foreground">{number}</text>
      <text x={584} y={y + 20.5} fontSize={13} fontWeight={600} className="fill-fd-foreground">{name}</text>
      {first && <Check x={742} y={y + 8} width={16} height={16} className="text-fd-muted-foreground" />}
    </g>
  );
}
