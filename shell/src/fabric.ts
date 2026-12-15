// The digital fabric under the dock: a grid of light seen from just above, running to a horizon, that
// swells like cloth, sinks under what hovers over it and carries a ring outward from where it is touched.
// It is drawn on a plain 2D canvas with the perspective worked out here, since the engine on Redox has no
// WebGL and does not paint CSS 3D transforms.

/** Something that hovers over the fabric: where it is across the screen, and how hard it presses (0 to 1). */
export type Floater = { x: number; weight: number };
/** A touch: where across the screen, and when (seconds, on the clock given to `draw`). */
export type Ripple = { x: number; born: number };

/** Where the horizon is, in pixels from the top of the canvas. */
export const HORIZON = 24;
/** How deep into the scene the dock's row stands: 1 is the near edge of the fabric. */
export const DOCK_DEPTH = 1.2;
const FAR = 8;
/** Pixels between two lines that run into the distance, at the near edge. */
const SPREAD = 92;
/** Lines across, in depth units, and how fast they come toward the viewer. */
const STEP = 0.25;
const FLOW = 0.12;
export const RIPPLE_LIFE = 2.6;

/** Height of the cloth's own swell at a point, in units of the eye's height above it. */
function swell(x: number, z: number, t: number): number {
  return 0.05 * Math.sin(0.55 * x + 0.9 * t) + 0.04 * Math.sin(1.3 * z - 1.3 * t) + 0.035 * Math.sin(0.4 * (x + 2 * z) + 0.6 * t);
}

/** The other way of moving, to be tried beside the first (`floor=wave`): the lines stand still and the
 *  cloth undulates, its waves running across it and toward the eye. */
function waves(x: number, z: number, t: number): number {
  return 0.08 * Math.sin(0.7 * x + 0.5 * z - 1.5 * t) + 0.06 * Math.sin(0.35 * x - 1.1 * z + 1.1 * t) + 0.03 * Math.sin(1.4 * z + 0.9 * t);
}

/** Across the screen in pixels to across the scene, at a depth. */
function across(px: number, width: number, z: number): number {
  return ((px - width / 2) * z) / SPREAD;
}

export function draw(ctx: CanvasRenderingContext2D, width: number, height: number, t: number, floaters: readonly Floater[], ripples: readonly Ripple[], wave = false) {
  const centre = width / 2;
  const drop = height - HORIZON;
  const pressed = floaters.map((f) => ({ x: across(f.x, width, DOCK_DEPTH), weight: f.weight }));
  const touched = ripples.map((r) => ({ x: across(r.x, width, DOCK_DEPTH), age: t - r.born }));

  const heightAt = (x: number, z: number) => {
    let h = wave ? waves(x, z, t) : swell(x, z, t);
    for (const p of pressed) {
      const dx = x - p.x;
      const dz = (z - DOCK_DEPTH) * 2.2;
      h -= (0.05 + 0.13 * p.weight) * Math.exp(-(dx * dx + dz * dz) / 1.1);
    }
    for (const r of touched) {
      const reach = Math.hypot(x - r.x, (z - DOCK_DEPTH) * 2.2) - 3.2 * r.age;
      h += 0.09 * Math.exp(-1.3 * r.age) * Math.sin(4 * reach) * Math.exp(-reach * reach * 0.9);
    }
    return h;
  };
  const sx = (x: number, z: number) => centre + (SPREAD * x) / z;
  const sy = (x: number, z: number) => HORIZON + (drop * (1 - heightAt(x, z))) / z;

  ctx.clearRect(0, 0, width, height);

  // The light at the horizon: a wide cyan haze, a warmer core, and the line itself.
  const haze = ctx.createRadialGradient(centre, HORIZON, 0, centre, HORIZON, width * 0.5);
  haze.addColorStop(0, "rgba(34, 227, 255, 0.2)");
  haze.addColorStop(1, "rgba(34, 227, 255, 0)");
  ctx.save();
  ctx.translate(0, HORIZON);
  ctx.scale(1, 0.035);
  ctx.translate(0, -HORIZON);
  ctx.fillStyle = haze;
  ctx.fillRect(0, HORIZON - width, width, 2 * width);
  const core = ctx.createRadialGradient(centre, HORIZON, 0, centre, HORIZON, width * 0.16);
  core.addColorStop(0, "rgba(255, 120, 220, 0.24)");
  core.addColorStop(1, "rgba(255, 120, 220, 0)");
  ctx.fillStyle = core;
  ctx.fillRect(0, HORIZON - width, width, 2 * width);
  ctx.restore();

  // Fainter with distance: one fade from the horizon down serves every line.
  const fade = (alpha: number) => {
    const g = ctx.createLinearGradient(0, HORIZON, 0, height);
    g.addColorStop(0, "rgba(34, 227, 255, 0)");
    g.addColorStop(0.18, `rgba(34, 227, 255, ${alpha * 0.35})`);
    g.addColorStop(1, `rgba(120, 240, 255, ${alpha})`);
    return g;
  };

  // Lines that run into the distance.
  const reach = Math.ceil(((centre + 60) * FAR) / SPREAD);
  const depths: number[] = [];
  for (let j = 0; j <= 14; j++) depths.push(0.86 * Math.pow(FAR / 0.86, j / 14));
  ctx.beginPath();
  for (let x = -reach; x <= reach; x++) {
    depths.forEach((z, j) => (j ? ctx.lineTo(sx(x, z), sy(x, z)) : ctx.moveTo(sx(x, z), sy(x, z))));
  }
  ctx.lineWidth = 1;
  ctx.strokeStyle = fade(0.36);
  ctx.stroke();

  // Lines across, coming toward the viewer.
  ctx.beginPath();
  for (let z = 0.86 + STEP - (wave ? 0 : (t * FLOW) % STEP); z <= FAR; z += STEP) {
    for (let px = -24; px <= width + 24; px += 24) {
      const x = across(px, width, z);
      px === -24 ? ctx.moveTo(px, sy(x, z)) : ctx.lineTo(px, sy(x, z));
    }
  }
  ctx.lineWidth = 4;
  ctx.strokeStyle = fade(0.07);
  ctx.stroke();
  ctx.lineWidth = 1.25;
  ctx.strokeStyle = fade(0.58);
  ctx.stroke();

  ctx.fillStyle = "rgba(190, 250, 255, 0.6)";
  ctx.fillRect(0, HORIZON - 0.5, width, 1);

  // The pool of light each floater throws on the cloth under it.
  for (const f of floaters) {
    const x = across(f.x, width, DOCK_DEPTH);
    const y = sy(x, DOCK_DEPTH);
    const radius = 44 + 14 * f.weight;
    const pool = ctx.createRadialGradient(f.x, y, 0, f.x, y, radius);
    pool.addColorStop(0, `rgba(34, 227, 255, ${0.2 + 0.22 * f.weight})`);
    pool.addColorStop(1, "rgba(34, 227, 255, 0)");
    ctx.save();
    ctx.translate(0, y);
    ctx.scale(1, 0.3);
    ctx.translate(0, -y);
    ctx.fillStyle = pool;
    ctx.fillRect(f.x - radius, y - radius, 2 * radius, 2 * radius);
    ctx.restore();
  }
}
