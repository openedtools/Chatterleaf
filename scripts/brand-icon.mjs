// The app icon in cut paper, from the same pieces as Home: torn sheets, a low sun, and the leaf
// with its pale torn rim. Everything is worked out from fixed numbers, so it draws the same each
// time. Coordinates are on a 512 square. Run with bun, because the torn leaf is the app's own code.
import { tornLeafPath } from '../desktop/src/lib/tornLeaf.ts';
import { WAVE } from './brand-mark.mjs';

const C = { accent: '#C4623F', deep: '#A94E2B', paper: '#FAF6EE', core: '#F7EDDE', sheet: '#F2EBDD', dusk: '#B9B8A6', blush: '#F3DDD0', rose: '#E3B7A2', clay: '#D79A7D', brick: '#CC7C5D', sun: '#E2A98F', shade: '#8E3F22' };
const hash = (v) => {
  const s = Math.sin(v * 12.9898) * 43758.5453;
  return s - Math.floor(s);
};

/** A sheet across the tile: a soft wave with a torn edge, filled to the foot */
function sheet([base, amp, cycles, phase], lift = 0) {
  const points = [];
  for (let x = -4; x <= 516; x += 3) {
    const u = (x / 512) * 2 * Math.PI * cycles + phase;
    points.push(`${x},${(512 * base + amp * (0.75 * Math.sin(u) + 0.25 * Math.sin(2.4 * u + 1.3)) + (hash(x * 0.37 + phase * 11 + lift) - 0.5) * 4 - lift).toFixed(1)}`);
  }
  return `M${points.join('L')}L516,520L-4,520Z`;
}
const torn = (layer, fill) => `<g filter="url(#lift)"><path d="${sheet(layer, 5)}" fill="${C.core}"/><path d="${sheet(layer)}" fill="${fill}"/></g>`;

const vein = (color, width, extra = '') => `<path d="${WAVE}" fill="none" stroke="${color}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round"${extra}/>`;

/** The torn leaf with its pale rim, `rim` wide, laid on the tile */
function leaf({ fill, rim = 9, width = 32, veinColor = C.paper, cut = false, scale, x = 256, y = 256 }) {
  return `<g transform="translate(${x} ${y}) scale(${scale}) translate(-259 -249)"><g filter="url(#drop)"><path d="${tornLeafPath(6.3, 6, rim)}" fill="${C.core}"/><path d="${tornLeafPath(1, 4)}" fill="${fill}"/></g><path d="${tornLeafPath(1, 4)}" fill="url(#tone)"/><clipPath id="rim"><path d="${tornLeafPath(6.3, 6, rim)}"/></clipPath>${cut ? `<mask id="cut" maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512">${vein('#fff', width)}</mask><g clip-path="url(#rim)"><g mask="url(#cut)">${vein(C.shade, width)}<g transform="translate(2 7)">${vein(veinColor, width)}</g></g></g>` : `<g clip-path="url(#rim)">${vein(veinColor, width)}</g>`}</g>`;
}

const scenes = {
  // Home's own scene
  scene: (small) => `<rect width="512" height="512" fill="${C.paper}"/><circle cx="112" cy="112" r="${small ? 0 : 44}" fill="${C.sun}"/>${torn([0.36, 22, 0.8, 0.5], C.dusk)}${torn([0.5, 24, 0.85, 2.4], C.rose)}${torn([0.66, 22, 0.95, 4.2], C.sheet)}${torn([0.8, 20, 0.9, 1.0], C.brick)}${leaf({ fill: C.accent, scale: small ? 0.96 : 0.84, y: 250, width: small ? 44 : 34, rim: small ? 14 : 11 })}`,
  // Calmer: two sheets and the sun
  calm: (small) => `<rect width="512" height="512" fill="${C.paper}"/><circle cx="112" cy="116" r="${small ? 0 : 46}" fill="${C.sun}"/>${torn([0.56, 20, 0.7, 0.5], C.dusk)}${torn([0.76, 20, 0.75, 2.6], C.brick)}${leaf({ fill: C.accent, scale: small ? 0.98 : 0.88, y: 252, width: small ? 44 : 34, rim: small ? 12 : 9 })}`,
  // Calmer, with the blush sheet in place of the sun
  blush: (small) => `<rect width="512" height="512" fill="${C.paper}"/>${torn([0.42, 20, 0.7, 0.5], C.dusk)}${torn([0.6, 20, 0.75, 2.6], C.rose)}${torn([0.79, 16, 0.7, 4.4], C.brick)}${leaf({ fill: C.accent, scale: small ? 0.98 : 0.88, y: 252, width: small ? 44 : 34, rim: small ? 12 : 9 })}`,
  // One low hill of each colour, the leaf mostly on open paper
  open: (small) => `<rect width="512" height="512" fill="${C.paper}"/>${torn([0.68, 18, 0.65, 0.4], C.dusk)}${torn([0.82, 16, 0.7, 2.8], C.rose)}${leaf({ fill: C.accent, scale: small ? 0.98 : 0.9, y: 244, width: small ? 44 : 34, rim: small ? 12 : 9 })}`,
  // The icon of today, in paper: a cream leaf on a terracotta sheet, its vein cut through
  classic: (small) => `<rect width="512" height="512" fill="${C.accent}"/>${small ? '' : `${torn([0.74, 24, 0.8, 0.6], C.brick).replace(C.core, C.clay)}${torn([0.88, 18, 0.9, 3.4], C.deep).replace(C.core, C.clay)}`}${leaf({ fill: C.paper, veinColor: C.accent, cut: !small, scale: small ? 0.96 : 0.86, width: small ? 42 : 34, rim: 9 })}`,
};

/** `shape`: 'square' (iPhone rounds it itself), 'tile' (Windows, the taskbar) or 'mac' (Apple's margin round the tile) */
export function paperIcon(name, shape, small = false) {
  const tile = { square: [0, 0], tile: [14, 108], mac: [50, 93] }[shape];
  const side = 512 - 2 * tile[0];
  const box = `x="${tile[0]}" y="${tile[0]}" width="${side}" height="${side}" rx="${tile[1]}"`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><defs>
<clipPath id="tile"><rect ${box}/></clipPath>
<filter id="lift" x="-10%" y="-20%" width="120%" height="140%"><feDropShadow dx="0" dy="-3" stdDeviation="5" flood-color="#3a2015" flood-opacity=".26"/></filter>
<filter id="drop" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="3" dy="9" stdDeviation="8" flood-color="#3a2015" flood-opacity=".38"/></filter>
<filter id="tileshadow" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="5" stdDeviation="6" flood-color="#000" flood-opacity=".28"/></filter>
<linearGradient id="tone" x1="1" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".16"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".12"/></linearGradient>
<filter id="grain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency=".55" numOctaves="3" seed="7"/><feColorMatrix values="0 0 0 0 .2  0 0 0 0 .1  0 0 0 0 .05  0 0 0 .24 -.05"/></filter>
</defs>${shape === 'mac' ? `<rect ${box} fill="${C.paper}" filter="url(#tileshadow)"/>` : ''}<g clip-path="url(#tile)"><g transform="translate(${tile[0]} ${tile[0]}) scale(${side / 512})">${scenes[name](small)}${small ? '' : '<rect width="512" height="512" filter="url(#grain)"/>'}</g></g></svg>\n`;
}
export const NAMES = Object.keys(scenes);
