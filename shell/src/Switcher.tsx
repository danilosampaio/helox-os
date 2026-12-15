import { useEffect, useRef } from "react";

import { useVeil } from "./veil";

export type Switched = { key: string; title: string; go: () => void };

/** The eye is `EYE` stage widths from the window in front. Each window further back stands `DEEPER`
 *  stage widths deeper, `ASIDE` to the right and `HIGHER` up, all turned by `TURN`. */
const EYE = 1.25;
const DEEPER = 0.32;
const ASIDE = 0.105;
const HIGHER = 0.035;
const TURN = -0.42;
/** How high a window is drawn, in parts of the stage's width, and how wide at most. */
const HIGH = 0.3;
const WIDEST = 0.56;
/** Where the window in front has its middle, in parts of the stage's height. */
const MIDDLE = 0.43;
/** How many places back a window is still drawn, and how much fainter each place makes it. */
const DEEPEST = 6;
const FAINTER = 0.16;
/** One Tab, and the coming in, in milliseconds. */
const MOVE = 230;
const COME = 260;
/** How many points the top and the bottom edge of a window may step from one strip to the next. */
const STEP = 1;

type Card = { item: Switched; picture: HTMLCanvasElement | null; mirror: HTMLCanvasElement | null };
type Seen = { x: number; k: number; y: number };

/** The window's picture as light: its colours mostly taken away and the rest in the desktop's light,
 *  lines as on a screen, a sheen at top and bottom. Made once, at most as large as it is drawn. */
function hologram(source: CanvasImageSource, wide: number, high: number): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(wide));
  canvas.height = Math.max(1, Math.round(high));
  const pen = canvas.getContext("2d")!;
  pen.drawImage(source, 0, 0, canvas.width, canvas.height);
  pen.globalCompositeOperation = "saturation";
  pen.globalAlpha = 0.55;
  pen.fillStyle = "hsl(0,0%,50%)";
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.globalAlpha = 1;
  pen.globalCompositeOperation = "multiply";
  pen.fillStyle = "#7fe9ff";
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.globalCompositeOperation = "screen";
  const sheen = pen.createLinearGradient(0, 0, 0, canvas.height);
  sheen.addColorStop(0, "rgba(34,227,255,0.28)");
  sheen.addColorStop(0.5, "rgba(34,227,255,0.06)");
  sheen.addColorStop(1, "rgba(34,227,255,0.18)");
  pen.fillStyle = sheen;
  pen.fillRect(0, 0, canvas.width, canvas.height);
  pen.globalCompositeOperation = "source-over";
  pen.fillStyle = "rgba(0,10,16,0.22)";
  for (let y = 0; y < canvas.height; y += 3) pen.fillRect(0, y, canvas.width, 1);
  return canvas;
}

/** The same picture upside down, fading out from its foot: its reflection in the floor. */
function reflection(picture: HTMLCanvasElement): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = picture.width;
  canvas.height = Math.ceil(picture.height * 0.45);
  const pen = canvas.getContext("2d")!;
  pen.translate(0, picture.height);
  pen.scale(1, -1);
  pen.drawImage(picture, 0, 0);
  pen.setTransform(1, 0, 0, 1, 0, 0);
  pen.globalCompositeOperation = "destination-in";
  const fade = pen.createLinearGradient(0, 0, 0, canvas.height);
  fade.addColorStop(0, "rgba(0,0,0,0.26)");
  fade.addColorStop(1, "rgba(0,0,0,0)");
  pen.fillStyle = fade;
  pen.fillRect(0, 0, canvas.width, canvas.height);
  return canvas;
}

/**
 * Alt+Tab: the open windows as holograms standing one behind the other, deeper and to the right, over a
 * floor of rings that mirrors them; the one that letting go of Alt will bring up in front. Each Tab
 * sends the one in front past the eye and brings the next one forward. It covers the screen below the
 * strip, the dock's place too (a window as large as it goes lies over the dock), and is drawn over
 * whatever window is in use (`data-over-windows`, see App.tsx).
 *
 * The pictures are Orbital's (`helox-window:N`, which the window program answers with a small copy of
 * the window numbered N); a window without one is a card with its name. The engine here has no
 * perspective of its own (no accelerated compositing), so the windows are drawn on a canvas in narrow
 * upright strips, each as high as that part of the window stands from the eye. What does not change
 * while it moves (the floor, each picture made into light and its reflection) is made once; a move
 * takes its place from the clock, not from how many frames there were.
 */
export function Switcher({ items, index }: { items: readonly Switched[]; index: number }) {
  useVeil(true, () => undefined);
  const canvas = useRef<HTMLCanvasElement>(null);
  const floor = useRef<HTMLCanvasElement>(null);
  const cards = useRef<Card[]>([]);
  const wanted = useRef(index);
  const draw = useRef(() => {});
  wanted.current = index;

  useEffect(() => {
    const stage = canvas.current;
    const under = floor.current;
    if (!stage || !under) return;
    const count = items.length;
    const ratio = window.devicePixelRatio || 1;
    const wide = Math.round(stage.clientWidth * ratio);
    const high = Math.round(stage.clientHeight * ratio);
    stage.width = under.width = wide;
    stage.height = under.height = high;
    const light = getComputedStyle(stage).color;
    const pen = stage.getContext("2d")!;
    const cardHigh = HIGH * wide;
    const footY = MIDDLE * high + cardHigh / 2;

    const seen = (x: number, y: number, z: number): Seen => {
      const k = EYE / (EYE + z);
      return { x: wide / 2 + x * wide * k, y: MIDDLE * high + y * wide * k, k };
    };

    // The floor: rings and rays round the place the windows stand on, drawn once.
    {
      const lay = under.getContext("2d")!;
      const centre = 0.45;
      const onFloor = (x: number, z: number) => {
        const s = seen(x, 0, z);
        return { x: s.x, y: MIDDLE * high + (footY - MIDDLE * high) * ((EYE / (EYE + z)) / (EYE / (EYE + centre))) };
      };
      lay.strokeStyle = light;
      lay.lineWidth = ratio;
      for (let ring = 1; ring <= 6; ring++) {
        lay.globalAlpha = 0.1 + 0.03 * (ring % 2);
        lay.beginPath();
        for (let n = 0; n <= 96; n++) {
          const turn = (n / 96) * 2 * Math.PI;
          const p = onFloor(0.12 * ring * Math.sin(turn), 0.12 * ring * Math.cos(turn) + centre);
          if (n) lay.lineTo(p.x, p.y);
          else lay.moveTo(p.x, p.y);
        }
        lay.stroke();
      }
      lay.globalAlpha = 0.16;
      for (let ray = 0; ray < 24; ray++) {
        const turn = (ray / 24) * 2 * Math.PI;
        const a = onFloor(0.13 * Math.sin(turn), 0.13 * Math.cos(turn) + centre);
        const b = onFloor(0.72 * Math.sin(turn), 0.72 * Math.cos(turn) + centre);
        lay.beginPath();
        lay.moveTo(a.x, a.y);
        lay.lineTo(b.x, b.y);
        lay.stroke();
      }
    }

    const widthOf = (card: Card) => (card.picture ? Math.min(WIDEST * wide, (cardHigh * card.picture.width) / card.picture.height) : cardHigh * 1.6);

    // The pictures, asked for once; a window without one is a card with its name.
    cards.current = items.map((item) => {
      const card: Card = { item, picture: null, mirror: null };
      const named = () => {
        const plain = document.createElement("canvas");
        plain.width = Math.round(cardHigh * 1.6);
        plain.height = Math.round(cardHigh);
        const write = plain.getContext("2d")!;
        write.fillStyle = "#06222e";
        write.fillRect(0, 0, plain.width, plain.height);
        write.fillStyle = "#cfffff";
        write.font = `600 ${Math.round(18 * ratio)}px monospace`;
        write.textAlign = "center";
        write.textBaseline = "middle";
        write.fillText(item.title.slice(0, 32).toUpperCase(), plain.width / 2, plain.height / 2, plain.width * 0.85);
        return plain;
      };
      const make = (source: CanvasImageSource, w: number, h: number) => {
        const scale = Math.min(1, cardHigh / h, (WIDEST * wide) / w);
        card.picture = hologram(source, w * scale, h * scale);
        card.mirror = reflection(card.picture);
      };
      if (item.key.startsWith("o")) {
        const picture = new Image();
        picture.onload = () => {
          make(picture, picture.naturalWidth, picture.naturalHeight);
          draw.current();
        };
        picture.src = `helox-window:${item.key.slice(1)}?${Date.now()}`;
      }
      if (!card.picture) {
        const plain = named();
        make(plain, plain.width, plain.height);
      }
      return card;
    });

    /** A window `away` places behind the one in front (less than 0: going past the eye), `coming` from
     *  0 to 1 as the whole stands up at the start. */
    const paintCard = (card: Card, away: number, coming: number) => {
      const picture = card.picture!;
      const fade = away < 0 ? 1 + away : Math.max(0, 1 - away * FAINTER);
      const shown = fade * coming;
      if (shown <= 0.01) return;
      const deeper = away + (1 - coming) * 0.8;
      const x = deeper * ASIDE;
      const y = -deeper * HIGHER;
      const z = deeper * DEEPER;
      const half = (widthOf(card) / wide) / 2;
      const [c, s] = [Math.cos(TURN), Math.sin(TURN)];
      const left = seen(x - half * c, y, z + half * s);
      const right = seen(x + half * c, y, z - half * s);
      const span = right.x - left.x;
      if (span < 2) return;
      const front = Math.abs(away) < 0.5;
      // As many strips as keep the edges' steps under the line drawn over them: few for a window that
      // stands almost as high at both edges, far fewer than one for every few points.
      const strips = Math.max(1, Math.min(Math.ceil(span / 2), Math.ceil(Math.abs(right.k - left.k) * cardHigh / 2 / (STEP * ratio))));
      const mirrorEvery = Math.max(1, Math.round(strips / Math.max(8, strips / 3)));
      const part = (t: number) => (t * right.k) / ((1 - t) * left.k + t * right.k);
      const w = picture.width;
      for (let n = 0; n < strips; n++) {
        const t0 = n / strips;
        const t1 = (n + 1) / strips;
        const tm = (t0 + t1) / 2;
        const k = left.k + (right.k - left.k) * tm;
        const stands = cardHigh * k;
        const middle = left.y + (right.y - left.y) * tm;
        const sx = part(t0) * w;
        const sw = Math.max(1, (part(t1) - part(t0)) * w);
        const dx = left.x + span * t0;
        const dw = span / strips + 0.7;
        pen.globalAlpha = shown * (front ? 0.97 : 0.8);
        pen.drawImage(picture, sx, 0, sw, picture.height, dx, middle - stands / 2, dw, stands);
        // Its reflection, as far under the floor as the window's foot is over it.
        const foot = middle + stands / 2;
        const mirrorTop = 2 * footY - foot;
        if (n % mirrorEvery === 0) {
          const last = Math.min(strips, n + mirrorEvery);
          const ex = part(last / strips) * w;
          // Fainter the higher the window floats over the floor: the ones far back hardly show in it.
          pen.globalAlpha = shown * Math.max(0, 1 - (footY - foot) / (cardHigh * 0.4));
          pen.drawImage(card.mirror!, sx, 0, Math.max(1, ex - sx), card.mirror!.height, dx, mirrorTop, (span * (last - n)) / strips + 0.7, stands * 0.45);
        }
        drawn.left = Math.min(drawn.left, dx);
        drawn.right = Math.max(drawn.right, dx + dw);
        drawn.top = Math.min(drawn.top, middle - stands / 2);
        drawn.bottom = Math.max(drawn.bottom, mirrorTop + stands * 0.45);
      }

      // Its edges in the desktop's light, as a glow under a thin line; the one in front with brackets.
      const [hl, hr] = [cardHigh * left.k, cardHigh * right.k];
      const corners: [number, number][] = [
        [left.x, left.y - hl / 2],
        [right.x, right.y - hr / 2],
        [right.x, right.y + hr / 2],
        [left.x, left.y + hl / 2],
      ];
      pen.strokeStyle = light;
      const passes: [number, number][] = front ? [[7, 0.16], [1.6, 0.9]] : [[4, 0.08], [1, 0.45]];
      for (const [width, alpha] of passes) {
        pen.lineWidth = width * ratio;
        pen.globalAlpha = shown * alpha;
        pen.beginPath();
        corners.forEach(([cx, cy], i) => (i ? pen.lineTo(cx, cy) : pen.moveTo(cx, cy)));
        pen.closePath();
        pen.stroke();
      }
      if (front) {
        const arm = 18 * ratio;
        const off = 8 * ratio;
        pen.lineWidth = 3 * ratio;
        pen.globalAlpha = shown * 0.9;
        const brackets: [number, number, number, number][] = [
          [left.x - off, left.y - hl / 2 - off, 1, 1],
          [right.x + off, right.y - hr / 2 - off, -1, 1],
          [right.x + off, right.y + hr / 2 + off, -1, -1],
          [left.x - off, left.y + hl / 2 + off, 1, -1],
        ];
        for (const [bx, by, dx, dy] of brackets) {
          pen.beginPath();
          pen.moveTo(bx + dx * arm, by);
          pen.lineTo(bx, by);
          pen.lineTo(bx, by + dy * arm);
          pen.stroke();
        }
      }
      pen.globalAlpha = 1;
    };

    let at = wanted.current;
    let from = at;
    let to = at;
    let began = 0;
    const opened = performance.now();
    let frames = 0;
    let slowest = 0;
    let spent = 0;
    let waited = 0;
    let lastFrame = 0;
    // What the last frame drew on, to be cleared before the next (the brackets and the glow stand out of
    // the windows by a few points).
    const none = () => ({ left: wide, right: 0, top: high, bottom: 0 });
    let drawn = { left: 0, right: wide, top: 0, bottom: high };

    const paint = (now: number) => {
      const start = performance.now();
      const coming = Math.min(1, (now - opened) / COME);
      const margin = 40 * ratio;
      pen.clearRect(drawn.left - margin, drawn.top - margin, drawn.right - drawn.left + 2 * margin, drawn.bottom - drawn.top + 2 * margin);
      pen.clearRect(0, 0, wide, high * 0.085 + 30 * ratio);
      drawn = none();
      // Moving, the pictures are scaled the quick way; at rest, the fine way.
      pen.imageSmoothingQuality = moving ? "low" : "high";
      const order = cards.current
        .map((card, i) => {
          // How far behind the one in front, between -1 (just sent past the eye) and count - 1.
          let away = (((i - at) % count) + count) % count;
          if (away > count - 1) away -= count;
          return { card, away };
        })
        .filter(({ away }) => away < DEEPEST)
        .sort((a, b) => b.away - a.away);
      const eased = 1 - (1 - coming) ** 3;
      for (const { card, away } of order) paintCard(card, away, eased);

      const name = cards.current[Math.round(((at % count) + count) % count) % count]?.item.title ?? "";
      pen.fillStyle = light;
      pen.globalAlpha = eased;
      pen.font = `600 ${Math.round(15 * ratio)}px monospace`;
      pen.textAlign = "center";
      pen.fillText(`◢  ${name.slice(0, 80).toUpperCase()}  ◣`, wide / 2, high * 0.085, wide * 0.8);
      pen.globalAlpha = 0.55 * eased;
      pen.font = `${Math.round(11 * ratio)}px monospace`;
      pen.fillText(`${(Math.round(((at % count) + count) % count) % count) + 1} / ${count}`, wide / 2, high * 0.085 + 22 * ratio);
      pen.globalAlpha = 1;
      frames++;
      spent += performance.now() - start;
      slowest = Math.max(slowest, performance.now() - start);
    };
    let moving = true;

    let frame = 0;
    const step = (now: number) => {
      frame = 0;
      if (lastFrame) waited += now - lastFrame;
      // A Tab that came while moving: on from where it is now, to one place further.
      let apart = wanted.current - to;
      while (apart > count / 2) apart -= count;
      while (apart < -count / 2) apart += count;
      if (Math.abs(apart) > 0.001) {
        from = at;
        to += apart;
        began = now;
      }
      const t = Math.min(1, (now - began) / MOVE);
      at = from + (to - from) * (1 - (1 - t) ** 3);
      moving = t < 1 || now - opened < COME;
      paint(now);
      lastFrame = moving ? now : 0;
      if (moving) frame = requestAnimationFrame(step);
    };
    draw.current = () => {
      if (!frame) frame = requestAnimationFrame(step);
    };
    draw.current();
    return () => {
      cancelAnimationFrame(frame);
      console.log(`switcher: ${frames} frames, ${Math.round(spent / Math.max(1, frames))} ms each drawing, one every ${Math.round(waited / Math.max(1, frames - 1))} ms, slowest ${Math.round(slowest)} ms, ${count} windows`);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [items]);

  useEffect(() => draw.current(), [index]);

  return (
    <div data-over-windows role="listbox" aria-label={items[index]?.title} className="fixed inset-x-0 top-7 bottom-0 z-50 bg-background/75">
      <canvas ref={floor} aria-hidden className="absolute inset-0 size-full text-primary" />
      <canvas ref={canvas} aria-hidden className="absolute inset-0 size-full text-primary" />
    </div>
  );
}
