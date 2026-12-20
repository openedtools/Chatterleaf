// The app's leaf as torn paper (owner, 2026-12-20, as on the iPhone): the mark's leaf outline
// with its rim nudged in and out by a fixed pattern (a slow wander and fine fibres), and a pale
// core pushed out further and unevenly, which shows where the paper tore. Worked out once per
// seed, in the mark's own 456 unit frame, and kept.

import { LEAF } from './mark.generated';

type Point = [number, number];

/** The leaf's outline as points along its curves (the mark uses only M, C and Z) */
function flatten(d: string): Point[] {
  const tokens = d.match(/[MCZ]|-?\d*\.?\d+/g) ?? [];
  const out: Point[] = [];
  let at: Point = [0, 0];
  let i = 0;
  let cmd = '';
  const num = () => Number(tokens[i++]);
  while (i < tokens.length) {
    if (/[MCZ]/.test(tokens[i])) cmd = tokens[i++];
    if (cmd === 'M') {
      at = [num(), num()];
      out.push(at);
      cmd = 'C';
    } else if (cmd === 'C') {
      const c1: Point = [num(), num()];
      const c2: Point = [num(), num()];
      const p: Point = [num(), num()];
      for (let k = 1; k <= 16; k++) {
        const t = k / 16;
        const u = 1 - t;
        out.push([
          u * u * u * at[0] + 3 * u * u * t * c1[0] + 3 * u * t * t * c2[0] + t * t * t * p[0],
          u * u * u * at[1] + 3 * u * u * t * c1[1] + 3 * u * t * t * c2[1] + t * t * t * p[1],
        ]);
      }
      at = p;
    } else {
      // Z
      i = tokens.length;
    }
  }
  return out;
}

function inside([x, y]: Point, poly: Point[]): boolean {
  let hit = false;
  for (let i = 0, j = poly.length - 1; i < poly.length; j = i++) {
    const [xi, yi] = poly[i];
    const [xj, yj] = poly[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) hit = !hit;
  }
  return hit;
}

/** Points every 3 units round the leaf, each with the direction out of it */
let rim: { p: Point; out: Point }[] | null = null;

function theRim() {
  if (rim) return rim;
  const line = flatten(LEAF);
  const even: Point[] = [line[0]];
  let last = line[0];
  let carry = 0;
  for (const p of [...line.slice(1), line[0]]) {
    let dx = p[0] - last[0];
    let dy = p[1] - last[1];
    let length = Math.hypot(dx, dy);
    while (carry + length >= 3) {
      const step = 3 - carry;
      const q: Point = [last[0] + (dx * step) / length, last[1] + (dy * step) / length];
      even.push(q);
      last = q;
      dx = p[0] - last[0];
      dy = p[1] - last[1];
      length = Math.hypot(dx, dy);
      carry = 0;
    }
    carry += length;
    last = p;
  }
  const n = even.length;
  rim = even.map((p, i) => {
    const before = even[(i - 1 + n) % n];
    const after = even[(i + 1) % n];
    let nx = after[1] - before[1];
    let ny = before[0] - after[0];
    const size = Math.max(Math.hypot(nx, ny), 0.0001);
    nx /= size;
    ny /= size;
    if (inside([p[0] + nx * 2, p[1] + ny * 2], line)) {
      nx = -nx;
      ny = -ny;
    }
    return { p, out: [nx, ny] };
  });
  return rim;
}

function hash(v: number) {
  const s = Math.sin(v * 12.9898) * 43758.5453;
  return s - Math.floor(s);
}

const made = new Map<string, string>();

/**
 * The torn outline as an SVG path in the mark's frame. `tear` is how rough the rim is; `grow`
 * pushes it all out, unevenly, for the pale core behind the colour.
 */
export function tornLeafPath(seed = 0, tear = 4, grow = 0): string {
  const key = `${seed}|${tear}|${grow}`;
  const done = made.get(key);
  if (done) return done;
  const points = theRim().map(({ p, out }, i) => {
    // A slow wander, as scissors and fingers never follow a line, plus fine torn fibres
    const wander = 0.55 * Math.sin(i * 0.071 + seed) + 0.3 * Math.sin(i * 0.19 + seed * 2.3);
    const fibre = (hash(i * 0.91 + seed * 7) - 0.5) * 0.75;
    // Wide where the paper tore at a slant, almost none elsewhere
    const core = grow * (1 + 0.8 * Math.sin(i * 0.043 + seed * 1.7) + 0.25 * Math.sin(i * 0.13 + seed));
    const d = core + tear * (wander + fibre);
    return `${(p[0] + out[0] * d).toFixed(1)},${(p[1] + out[1] * d).toFixed(1)}`;
  });
  const path = `M${points.join('L')}Z`;
  made.set(key, path);
  return path;
}

/** Pale streaks and darker flecks, like the fibres in coloured craft paper, in a square tile */
export function fibres(tile: number): { light: string[]; dark: string[] } {
  let seed = 0x2545f491;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 2 ** 32;
  };
  const scale = tile / 160;
  const light: string[] = [];
  const dark: string[] = [];
  for (let i = 0; i < 140; i++) {
    const x = next() * tile;
    const y = next() * tile;
    const angle = next() * Math.PI * 2;
    const length = (4 + next() * 12) * scale;
    const bend = (next() - 0.5) * 6 * scale;
    const cx = x + (Math.cos(angle) * length) / 2 - Math.sin(angle) * bend;
    const cy = y + (Math.sin(angle) * length) / 2 + Math.cos(angle) * bend;
    const ex = x + Math.cos(angle) * length;
    const ey = y + Math.sin(angle) * length;
    const f = (v: number) => v.toFixed(1);
    light.push(`M${f(x)},${f(y)}Q${f(cx)},${f(cy)} ${f(ex)},${f(ey)}`);
  }
  for (let i = 0; i < 70; i++) {
    const r = (0.3 + next() * 0.8) * scale * 0.5;
    const x = next() * tile;
    const y = next() * tile;
    dark.push(`M${(x - r).toFixed(1)},${y.toFixed(1)}a${r.toFixed(2)},${r.toFixed(2)} 0 1 0 ${(2 * r).toFixed(2)},0a${r.toFixed(2)},${r.toFixed(2)} 0 1 0 ${(-2 * r).toFixed(2)},0`);
  }
  return { light, dark };
}
