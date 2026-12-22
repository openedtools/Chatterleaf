// The Chatterleaf mark, drawn once as vectors: a leaf whose stem is a speech bubble's tail, and a
// sound wave for its middle vein. Both are kept apart so the wave can move on its own.
// Coordinates are on a 512 square. Used by scripts/brand-assets.mjs.

export const TERRACOTTA = '#C4623F';
export const CREAM = '#FAF6EE';

/** Smooth curves through the given points (Catmull-Rom); the ends of a run stay sharp. */
export function through(points) {
  const at = (i) => points[Math.max(0, Math.min(points.length - 1, i))];
  const n = (v) => Number(v.toFixed(1));
  let d = '';
  for (let i = 0; i < points.length - 1; i += 1) {
    const [a, b, c, e] = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    d += `C${n(b[0] + (c[0] - a[0]) / 6)} ${n(b[1] + (c[1] - a[1]) / 6)} ${n(c[0] - (e[0] - b[0]) / 6)} ${n(c[1] - (e[1] - b[1]) / 6)} ${n(c[0])} ${n(c[1])}`;
  }
  return d;
}

const RIGHT = [[460, 70], [458, 130], [461, 190], [455, 250], [439, 302], [413, 344], [372, 385], [318, 411], [252, 419], [188, 407], [134, 386]];
const TAIL = [[134, 386], [96, 410], [52, 429]];
const STEM = [[52, 429], [74, 388], [87, 338]];
const LEFT = [[87, 338], [75, 282], [82, 228], [107, 177], [151, 129], [208, 93], [276, 75], [346, 74], [400, 82], [436, 79], [460, 70]];

export const LEAF = `M460 70${[RIGHT, TAIL, STEM, LEFT].map(through).join('')}Z`;
/** Drawn as a line: three peaks, the middle one tallest, starting at the stem. */
export const WAVE =
  'M70 332C94 298 122 290 142 287C172 283 168 219 191 219C217 219 212 330 237 330C263 330 258 160 284 160C310 160 308 301 334 301C356 301 352 219 375 219C394 219 392 254 423 248';
export const WAVE_WIDTH = 30;

const line = (color) => `<path d="${WAVE}" fill="none" stroke="${color}" stroke-width="${WAVE_WIDTH}" stroke-linecap="round" stroke-linejoin="round"/>`;

/** The transparent mark: the wave is cut out of the leaf. */
export const markSvg = (color = TERRACOTTA) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="28 22 456 456"><mask id="w" maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512"><rect width="512" height="512" fill="#fff"/>${line('#000')}</mask><path d="${LEAF}" fill="${color}" mask="url(#w)"/></svg>\n`;

/** The app icon. `rounded` is the desktop tile; iOS wants a full square and rounds it itself. */
export const iconSvg = (rounded) => {
  const tile = rounded ? '<rect x="18" y="18" width="476" height="476" rx="108"' : '<rect width="512" height="512"';
  const scale = rounded ? 0.92 : 0.96;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512">${tile} fill="${TERRACOTTA}"/><g transform="translate(256 256) scale(${scale}) translate(-259 -249)"><path d="${LEAF}" fill="${CREAM}"/>${line(TERRACOTTA)}</g></svg>\n`;
};

/** Decoration for both apps (plan PY3). One closed or open curve each, written as absolute M, C and Z. */
export const SPRIG_STEM = 'M40 118C38 90 45 60 38 22';
export const SPRIG_LEAVES = [
  'M41 86C51 67 68 64 77 69C72 84 58 92 41 86Z',
  'M42 67C31 52 14 50 5 55C10 69 26 77 42 67Z',
  'M41 47C49 30 64 27 72 31C68 44 56 52 41 47Z',
  'M39 35C31 20 18 18 10 22C14 33 26 41 39 35Z',
  'M38 22C31 11 35 3 42 0C49 7 48 17 38 22Z',
];
export const UNDERLINE = 'M2 7C28 2 52 11 82 6C112 1 134 10 158 5';
const down = 'C640 180 640 180 640 180C0 180 0 180 0 180Z';
/** Back, middle and front, on 640 by 180. The front one is the page itself. */
export const HILLS = [
  `M0 92C80 58 170 60 262 88C352 114 470 66 640 78${down}`,
  `M0 124C120 78 210 88 318 116C430 144 540 108 640 96${down}`,
  `M0 150C110 132 220 118 342 142C450 162 560 150 640 132${down}`,
];
