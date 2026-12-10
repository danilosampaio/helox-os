import { useEffect, useRef } from "react";

import { useVeil } from "./veil";

export type Switched = { key: string; title: string; go: () => void };

/** How far a window to the side is turned, and how far to the side and into the depth the first and each
 *  further one stands, in parts of the stage's width. The eye is `EYE` stage widths from the stage. */
const TURN = (64 * Math.PI) / 180;
const ASIDE = 0.37;
const FURTHER = 0.115;
const BACK = 0.1;
const EYE = 1.15;
/** The widest and highest a window is drawn when it faces the eye, in parts of the stage. */
const WIDEST = 0.52;
const HIGHEST = 0.62;
/** Where the windows' middle is, in parts of the stage's height: the floor is where their feet are. */
const MIDDLE = 0.43;
/** The width of the strips a turned window is drawn in, in the canvas's own points. */
const STRIP = 3;

type Card = { item: Switched; picture: HTMLImageElement | null; ready: boolean };

/**
 * Alt+Tab: the open windows as pictures standing on a floor that mirrors them, the one that letting go
 * of Alt will bring up in the middle, facing the eye, and the others turned to either side of it, each
 * Tab bringing the next to the middle. It covers the screen below the strip, the dock's place too (a
 * window as large as it goes lies over the dock), and is drawn over whatever window is in use
 * (`data-over-windows`, see App.tsx).
 *
 * The pictures are Orbital's (`helox-window:N`, which the window program answers with a small copy of
 * the window numbered N); a window without one is a plain card with its name. The engine here has no
 * perspective of its own (no accelerated compositing), so the turned windows are drawn on a canvas in
 * narrow upright strips, each as high as that part of the window stands from the eye.
 */
export function Switcher({ items, index }: { items: readonly Switched[]; index: number }) {
  useVeil(true, () => undefined);
  const canvas = useRef<HTMLCanvasElement>(null);
  const cards = useRef<Card[]>([]);
  const wanted = useRef(index);
  const at = useRef(index);
  const draw = useRef(() => {});
  wanted.current = index;

  // The pictures, asked for once, when the windows are first shown.
  useEffect(() => {
    cards.current = items.map((item) => {
      const card: Card = { item, picture: null, ready: false };
      if (item.key.startsWith("o")) {
        const picture = new Image();
        picture.onload = () => {
          card.ready = true;
          draw.current();
        };
        picture.src = `helox-window:${item.key.slice(1)}?${Date.now()}`;
        card.picture = picture;
      }
      return card;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    const stage = canvas.current;
    if (!stage) return;
    const count = items.length;
    const ratio = window.devicePixelRatio || 1;
    const wide = Math.round(stage.clientWidth * ratio);
    const high = Math.round(stage.clientHeight * ratio);
    stage.width = wide;
    stage.height = high;
    const mirror = document.createElement("canvas");
    mirror.width = wide;
    mirror.height = high;
    const light = getComputedStyle(stage).color;

    /** Where a window `away` places from the middle stands: its two upright edges on the canvas (left
     *  to right), each with the scale things have at its depth. */
    const place = (away: number, cardWide: number) => {
      const side = Math.sign(away);
      const far = Math.abs(away);
      const turn = Math.min(far, 1) * TURN;
      const centre = side * (far <= 1 ? far * ASIDE : ASIDE + (far - 1) * FURTHER) * wide;
      const depth = (far <= 1 ? far * BACK : BACK + (far - 1) * BACK * 0.9) * wide;
      // The edge on the outside is the nearer one: the windows stand as on the inside of a ring.
      const half = cardWide / 2;
      const edge = (which: -1 | 1) => {
        const x = centre + which * half * Math.cos(turn);
        const z = depth - which * side * half * Math.sin(turn);
        const scale = (EYE * wide) / (EYE * wide + z);
        return { x: wide / 2 + x * scale, scale };
      };
      return [edge(-1), edge(1)] as const;
    };

    const paint = () => {
      const pen = stage.getContext("2d");
      const under = mirror.getContext("2d");
      if (!pen || !under) return;
      pen.clearRect(0, 0, wide, high);
      under.clearRect(0, 0, wide, high);
      const middle = MIDDLE * high;
      const order = cards.current
        .map((card, i) => {
          // The short way round from the window in the middle.
          let away = i - at.current;
          while (away > count / 2) away -= count;
          while (away < -count / 2) away += count;
          return { card, away };
        })
        .filter(({ away }) => Math.abs(away) < 3.6)
        .sort((a, b) => Math.abs(b.away) - Math.abs(a.away));

      for (const { card, away } of order) {
        const picture = card.ready ? card.picture : null;
        const shape = picture ? picture.naturalWidth / picture.naturalHeight : 16 / 10;
        const cardHigh = Math.min(HIGHEST * high, (WIDEST * wide) / shape);
        const cardWide = cardHigh * shape;
        const [left, right] = place(away, cardWide);
        const span = right.x - left.x;
        if (span < 2) continue;
        const front = Math.abs(away) < 0.5;
        const dim = Math.max(0, 1 - Math.max(0, Math.abs(away) - 2.6));

        // In upright strips: how high each stands, and which part of the picture it shows (a part
        // nearer the eye takes more of the screen than the same part farther off).
        const strips = Math.max(1, Math.ceil(span / STRIP));
        for (let n = 0; n < strips; n++) {
          const t0 = n / strips;
          const t1 = (n + 1) / strips;
          const tm = (t0 + t1) / 2;
          const scale = left.scale + (right.scale - left.scale) * tm;
          const part = (t: number) => (t * right.scale) / ((1 - t) * left.scale + t * right.scale);
          const stands = cardHigh * scale;
          const x = left.x + span * t0;
          const w = span / strips + 0.6;
          const top = middle - stands / 2;
          if (picture) {
            const from = part(t0) * picture.naturalWidth;
            const to = part(t1) * picture.naturalWidth;
            pen.globalAlpha = dim;
            pen.drawImage(picture, from, 0, Math.max(1, to - from), picture.naturalHeight, x, top, w, stands);
            under.save();
            under.translate(0, 2 * (middle + stands / 2));
            under.scale(1, -1);
            under.globalAlpha = dim;
            under.drawImage(picture, from, 0, Math.max(1, to - from), picture.naturalHeight, x, top, w, stands);
            under.restore();
          } else {
            pen.globalAlpha = dim;
            pen.fillStyle = "#04121b";
            pen.fillRect(x, top, w, stands);
          }
        }
        pen.globalAlpha = dim;

        // Its outline, in the desktop's light; the one in the middle brighter.
        const [hl, hr] = [cardHigh * left.scale, cardHigh * right.scale];
        pen.beginPath();
        pen.moveTo(left.x, middle - hl / 2);
        pen.lineTo(right.x, middle - hr / 2);
        pen.lineTo(right.x, middle + hr / 2);
        pen.lineTo(left.x, middle + hl / 2);
        pen.closePath();
        pen.strokeStyle = light;
        pen.lineWidth = (front ? 2 : 1) * ratio;
        pen.globalAlpha = dim * (front ? 0.95 : 0.4);
        pen.stroke();
        pen.globalAlpha = 1;

        if (!picture) {
          pen.fillStyle = light;
          pen.globalAlpha = dim * 0.8;
          pen.font = `${Math.round(13 * ratio * left.scale)}px monospace`;
          pen.textAlign = "center";
          pen.fillText(card.item.title.slice(0, 28).toUpperCase(), (left.x + right.x) / 2, middle, span * 0.9);
          pen.globalAlpha = 1;
        }
      }

      // The floor: what stands on it shows in it, fainter the farther down.
      const floor = middle + (HIGHEST * high) / 2 - high * 0.08;
      const fade = under.createLinearGradient(0, floor, 0, high);
      fade.addColorStop(0, "rgba(0,0,0,0.42)");
      fade.addColorStop(0.75, "rgba(0,0,0,0)");
      under.globalCompositeOperation = "destination-in";
      under.fillStyle = fade;
      under.fillRect(0, 0, wide, high);
      under.globalCompositeOperation = "source-over";
      pen.globalCompositeOperation = "destination-over";
      pen.drawImage(mirror, 0, 0);
      pen.globalCompositeOperation = "source-over";

      // The name of the window in the middle.
      const name = cards.current[Math.round(((at.current % count) + count) % count)]?.item.title ?? "";
      pen.fillStyle = light;
      pen.font = `600 ${Math.round(13 * ratio)}px monospace`;
      pen.textAlign = "center";
      pen.fillText(name.slice(0, 80).toUpperCase(), wide / 2, high * 0.07, wide * 0.8);
    };

    // Each Tab moves the middle one place on, the short way round, in a fifth of a second.
    let frame = 0;
    const step = () => {
      let apart = wanted.current - at.current;
      while (apart > count / 2) apart -= count;
      while (apart < -count / 2) apart += count;
      if (Math.abs(apart) < 0.01) {
        at.current = wanted.current;
        paint();
        frame = 0;
        return;
      }
      at.current += apart * 0.34;
      paint();
      frame = requestAnimationFrame(step);
    };
    draw.current = () => {
      if (!frame) frame = requestAnimationFrame(step);
    };
    draw.current();
    return () => cancelAnimationFrame(frame);
  }, [items, index]);

  return (
    <div data-over-windows role="listbox" aria-label={items[index]?.title} className="fixed inset-x-0 top-7 bottom-0 z-50 bg-background/75">
      <canvas ref={canvas} aria-hidden className="size-full text-primary" />
    </div>
  );
}
