// Draws the App Store pictures: a headline, the app's own hills and leaves, and a real screen on a
// phone (or iPad) that runs off the bottom. The hills carry on from one picture to the next.
//   node ios/store/pictures.mjs <folder of screens> <output folder> [--ipad]
// The screens come from ios/QuireUITests/StoreShots.swift (see README.md beside this file).

import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, existsSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { LEAF, WAVE, SPRIG_STEM, SPRIG_LEAVES, CREAM } from '../../frontend/scripts/brand-mark.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const require = createRequire(join(here, '../../frontend/package.json'));
const { chromium } = require('@playwright/test');
const args = process.argv.slice(2);
const ipad = args.includes('--ipad');
const [from, to] = args.filter((a) => !a.startsWith('--')).map((p) => resolve(p));
mkdirSync(to, { recursive: true });

const W = ipad ? 2064 : 1320, H = ipad ? 2752 : 2868;
const device = ipad ? 'iPad' : 'iPhone';
const font = (file) => `data:font/ttf;base64,${readFileSync(join(here, '../Quire/Fonts', file)).toString('base64')}`;
const shot = (name) => {
  const file = join(from, `${name}.png`);
  if (!existsSync(file)) throw new Error(`No screen called ${name} in ${from}`);
  return `data:image/png;base64,${readFileSync(file).toString('base64')}`;
};

const C = { cream: CREAM, ink: '#2B2622', terra: '#C4623F', rust: '#A94E2B', blush: '#F0C9B4', sage: '#5D6742', moss: '#8E9A6C', mist: '#DDE1CC', night: '#26303F', dusk: '#4D6280', plum: '#8A4254', rose: '#D9A9B0', gold: '#E0AE4F', sand: '#F1E3C8' };

const leaf = (x, y, size, turn, color, vein, extra = '') =>
  `<svg class="cut" style="left:${x}px;top:${y}px;width:${size}px;height:${size}px;transform:rotate(${turn}deg);${extra}" viewBox="28 22 456 456"><path d="${LEAF}" fill="${color}"/><path d="${WAVE}" fill="none" stroke="${vein}" stroke-width="28" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
const sprig = (x, y, height, turn, fill, stem) =>
  `<svg class="cut" style="left:${x}px;top:${y}px;height:${height}px;width:${(height * 84) / 122}px;transform:rotate(${turn}deg)" viewBox="-1 -2 84 122"><path d="${SPRIG_STEM}" fill="none" stroke="${stem}" stroke-width="3" stroke-linecap="round"/>${SPRIG_LEAVES.map((d) => `<path d="${d}" fill="${fill}"/>`).join('')}</svg>`;
const disc = (x, y, size, color) => `<div class="cut" style="left:${x}px;top:${y}px;width:${size}px;height:${size}px;border-radius:50%;background:${color}"></div>`;
const tag = (x, y, turn, text, bg, ink) => `<div class="tag" style="left:${x}px;top:${y}px;transform:rotate(${turn}deg);background:${bg};color:${ink}">${text}</div>`;

// The phone
const PW = ipad ? 1560 : 1010;                       // the screen's width on the picture
const PX = (W - PW) / 2, PY = ipad ? 1010 : 905;      // where the screen starts
const B = ipad ? 34 : 26, R = ipad ? 58 : 128;       // bezel, corner
const k = PW / W;                                    // a real pixel, on the picture
/** A piece of the real screen, lifted off it and shown larger. In real pixels: x, y, width, height. */
const lift = (name, [x, y, w, h], left, top, scale, turn, radius = 40) => {
  const s = scale;
  return `<div class="lift" style="left:${left}px;top:${top}px;width:${w * s}px;height:${h * s}px;border-radius:${radius}px;transform:rotate(${turn}deg)"><img src="${shot(name)}" style="left:${-x * s}px;top:${-y * s}px;width:${W * s}px"></div>`;
};

// One landscape, six pictures wide: each picture shows its own stretch, in its own colours
const ridge = (n, base, sway, seed) => {
  let d = `M0 ${H}`;
  const at = (x) => base + sway * (Math.sin(x / 520 + seed) * 0.6 + Math.sin(x / 1130 + seed * 2.1) * 0.8);
  for (let x = 0; x <= W; x += 40) d += `L${x} ${at(n * W + x).toFixed(1)}`;
  return `${d}L${W} ${at(n * W + W).toFixed(1)}L${W} ${H}Z`;
};
const hills = (n, colors) => `<svg class="cut" style="left:0;top:0;width:${W}px;height:${H}px" viewBox="0 0 ${W} ${H}">${colors.map((c, i) => `<path d="${ridge(n, H * (0.45 + i * 0.16), 130 - i * 15, i * 1.7 + 0.4)}" fill="${c}"/>`).join('')}</svg>`;

const p = ipad
  ? { head: 168, sub: 58, top: 190 }
  : { head: 138, sub: 50, top: 190 };
const right = PX + PW, art = (phone, pad) => (ipad ? pad : phone);

const cards = [
  {
    file: '1-private', bg: C.night, ink: C.cream, hills: ['#33415A', '#4D6280', '#3A2E3E'], screen: 'recording-dark', frame: '#0E1116',
    head: `AI notes, made<br>on your ${device}`, sub: 'Works offline. No cloud, unless you add one.',
    behind: disc(art(150, 300), art(660, 700), art(230, 280), C.sand) + disc(art(215, 380), art(630, 665), art(220, 268), C.night).replace('class="cut" style="', 'class="cut" style="filter:none;')
      + [[120, 130], [1190, 110], [1100, 700], [660, 60], [70, 470], [1240, 420]].map(([x, y], i) => disc((x * W) / 1320, y, i % 2 ? 14 : 20, C.gold)).join(''),
    front: sprig(right - art(100, 60), art(2240, 2000), art(520, 640), 10, C.moss, C.sand),
  },
  {
    file: '2-remembered', bg: C.terra, ink: C.cream, hills: ['#D27A57', '#B5542F', '#9A4524'], screen: 'summary',
    head: 'Every meeting,<br>remembered', sub: 'Transcript, summary and who does what',
    behind: disc(W - art(330, 560), art(640, 730), art(300, 360), C.gold),
    front: leaf(art(40, 150), art(655, 690), art(300, 330), -12, C.sage, C.cream) + leaf(right - art(20, 60), art(2420, 2200), art(280, 380), 22, C.blush, C.rust),
  },
  {
    file: '3-promised', bg: C.sand, ink: C.ink, hills: ['#E3B98F', '#CF8259', '#A94E2B'], screen: 'person',
    head: 'See who said<br>they’d do what', sub: 'Every promise, gathered by person',
    behind: sprig(art(110, 300), art(585, 655), art(350, 360), -8, C.terra, C.ink) + sprig(art(290, 480), art(690, 760), art(230, 240), 12, C.sage, C.ink),
    front: 'agreed',
  },
  {
    file: '4-people', bg: C.sage, ink: C.cream, hills: ['#7C8859', '#A6AF85', '#48522F'], screen: 'web-chosen',
    head: 'Know who<br>meets with whom', sub: 'Their meetings, drawn as one web',
    behind: disc(art(60, 160), art(700, 740), art(250, 320), C.gold),
    front: leaf(right - art(330, 400), art(640, 675), art(310, 340), 10, C.plum, C.sand),
  },
  {
    file: '5-ai', bg: C.blush, ink: C.ink, hills: ['#E5A587', '#8A4254', '#5F2B3A'], screen: 'folder',
    head: 'Hand a whole<br>folder to your AI', sub: 'Copy it once, then ask anything',
    behind: '',
    front: 'menu',
  },
  {
    file: '6-yours', bg: C.dusk, ink: C.cream, hills: ['#7389A6', '#8E9A6C', '#5D6742'], screen: 'home',
    head: 'Plain files,<br>always yours', sub: 'Kept as text, in a folder you choose',
    behind: disc(art(90, W - 560), art(690, 740), art(240, 320), C.gold),
    front: tag(art(205, 560), art(655, 2030), -5, 'Transcripts', C.cream, C.ink) + tag(art(560, 960), art(700, 2200), 4, 'Summaries and notes', C.gold, C.ink) + tag(art(330, 640), art(832, 2380), -2, 'Works with Mac and Windows', C.terra, C.cream),
  },
];

const special = {
  agreed: () => (ipad ? lift('person', [572, 358, 1444, 508], 330, 1245, 1.15, -2, 34) : lift('person', [57, 621, 1206, 656], 38, 1362, 1.03, -3, 56)),
  menu: () => (ipad ? lift('folder', [42, 1262, 444, 280], 130, 1720, 2.3, -3, 60) : lift('folder', [285, 1493, 748, 486], 215, 2050, 1.2, -3, 96)),
};

const page = (c, n) => `<!doctype html><meta charset="utf-8"><style>
@font-face{font-family:Leaf Serif;src:url(${font('QuireSerif-SemiBold.ttf')})}@font-face{font-family:Leaf Sans;src:url(${font('QuireSans-Medium.ttf')})}@font-face{font-family:Leaf Bold;src:url(${font('QuireSans-SemiBold.ttf')})}
*{margin:0;box-sizing:border-box}body{width:${W}px;height:${H}px;background:${c.bg};position:relative;overflow:hidden}
.cut{position:absolute;filter:drop-shadow(7px 9px 0 rgba(30,20,10,.16))}
h1{position:absolute;top:${p.top}px;width:100%;text-align:center;font:400 ${p.head}px/1.06 'Leaf Serif';letter-spacing:-.022em;color:${c.ink}}
h2{position:absolute;top:${p.top + p.head * 2.12 + 34}px;width:100%;text-align:center;font:400 ${p.sub}px/1.3 'Leaf Sans';color:${c.ink}}
.phone{position:absolute;left:${PX - B}px;top:${PY - B}px;width:${PW + 2 * B}px;height:${PW * (H / W) + 2 * B}px;border-radius:${R}px;background:${c.frame ?? '#1C1917'};box-shadow:22px 26px 0 rgba(30,20,10,.2)}
.phone img{position:absolute;left:${B}px;top:${B}px;width:${PW}px;border-radius:${R - B}px}
.lift{position:absolute;overflow:hidden;box-shadow:16px 20px 0 rgba(30,20,10,.22),0 0 0 3px rgba(43,38,34,.1)}.lift img{position:absolute}
.tag{position:absolute;padding:${art('22px 38px', '28px 48px')};border-radius:16px;font:400 ${art(50, 78)}px/1.2 'Leaf Bold';white-space:nowrap;box-shadow:10px 12px 0 rgba(30,20,10,.22)}
</style>${hills(n, c.hills)}${c.behind}<h1>${c.head}</h1><h2>${c.sub}</h2><div class="phone"><img src="${shot(c.screen)}"></div>${special[c.front]?.() ?? c.front}`;

const browser = await chromium.launch();
const tab = await browser.newPage({ viewport: { width: W, height: H } });
for (const [n, c] of cards.entries()) {
  await tab.setContent(page(c, n));
  await tab.evaluate(async () => { await document.fonts.ready; await Promise.all([...document.images].map((i) => i.decode())); });
  await tab.screenshot({ path: join(to, `${c.file}.jpg`), type: 'jpeg', quality: 95 });
}
await browser.close();
console.log(`Drew ${cards.length} pictures, ${W} by ${H}, in ${to}`);
