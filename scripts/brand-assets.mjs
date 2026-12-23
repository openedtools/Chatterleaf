// Generates every brand image from the mark drawn in scripts/brand-mark.mjs (spec F-UI-9, plan
// WP7; the Chatterleaf mark was chosen by the owner on 2026-12-16).
//   brand/source/mark.svg        transparent mark: sidebar, About, installer images
//   brand/source/app-icon.svg    the paper icon (scripts/brand-icon.mjs): app, taskbar, tray and .exe icon
// Outputs:
//   brand/generated/app-icon.png        the app icon, 1024 px
//   desktop/src-tauri/icons/            the .png sizes, the .ico and, on a Mac, the .icns
//   brand/generated/preview-<n>.png     the app icon at 16, 32, 64 and 256 px (AC-UI-6)
//   ios Mark.imageset/mark.png          the mark inside the iPhone and iPad app (512 px)
//   ios AppIcon.png                     the full square iOS rounds itself (1024 px, opaque)
//   desktop/src-tauri/icons/installer/header.bmp    150 x 57, Windows installer header
//   desktop/src-tauri/icons/installer/sidebar.bmp   164 x 314, Windows installer welcome and finish pages
// Usage: bun scripts/brand-assets.mjs   (uses Playwright's Chromium; no network)
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { paperIcon } from './brand-icon.mjs';
import { HILLS, LEAF, markSvg, SPRIG_LEAVES, SPRIG_STEM, UNDERLINE, WAVE, WAVE_WIDTH } from './brand-mark.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const BRAND = path.join(ROOT, 'brand');
const GENERATED = path.join(BRAND, 'generated');
const ICONS = path.join(ROOT, 'desktop', 'src-tauri', 'icons');
const INSTALLER = path.join(ICONS, 'installer');
const IOS = path.join(ROOT, 'ios', 'Quire', 'Assets.xcassets');
const { chromium } = createRequire(path.join(ROOT, 'desktop', 'package.json'))('@playwright/test');
const dataUrl = (svg) => `data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}`;
const MARK = dataUrl(markSvg());
const PAPER = '#FAF6EE';

/** 24-bit bottom-up BMP from RGBA pixels (what NSIS expects). */
export function encodeBmp(width, height, rgba) {
  const rowSize = Math.ceil((width * 3) / 4) * 4;
  const size = 54 + rowSize * height;
  const buf = Buffer.alloc(size);
  buf.write('BM', 0);
  buf.writeUInt32LE(size, 2);
  buf.writeUInt32LE(54, 10);
  buf.writeUInt32LE(40, 14);
  buf.writeInt32LE(width, 18);
  buf.writeInt32LE(height, 22);
  buf.writeUInt16LE(1, 26);
  buf.writeUInt16LE(24, 28);
  buf.writeUInt32LE(rowSize * height, 34);
  for (let y = 0; y < height; y += 1) {
    const row = 54 + (height - 1 - y) * rowSize;
    for (let x = 0; x < width; x += 1) {
      const i = (y * width + x) * 4;
      buf[row + x * 3] = rgba[i + 2];
      buf[row + x * 3 + 1] = rgba[i + 1];
      buf[row + x * 3 + 2] = rgba[i];
    }
  }
  return buf;
}

/** Windows icon file holding PNG pictures, one for each size */
export function encodeIco(pictures) {
  const head = Buffer.alloc(6 + 16 * pictures.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(pictures.length, 4);
  let at = head.length;
  pictures.forEach(({ size, png }, i) => {
    const o = 6 + 16 * i;
    head[o] = size % 256; // 0 means 256
    head[o + 1] = size % 256;
    head.writeUInt16LE(1, o + 4);
    head.writeUInt16LE(32, o + 6);
    head.writeUInt32LE(png.length, o + 8);
    head.writeUInt32LE(at, o + 12);
    at += png.length;
  });
  return Buffer.concat([head, ...pictures.map((p) => p.png)]);
}

async function render(page, html, width, height) {
  await page.setViewportSize({ width, height });
  await page.setContent(`<html><body style="margin:0;width:${width}px;height:${height}px;overflow:hidden;background:transparent">${html}</body></html>`);
  await page.evaluate(() => Promise.all(Array.from(document.images).map((img) => img.decode())));
  return page;
}

async function pixels(page, width, height) {
  const png = await page.screenshot({ clip: { x: 0, y: 0, width, height } });
  return page.evaluate(async ({ b64, width, height }) => {
    const img = new Image();
    img.src = `data:image/png;base64,${b64}`;
    await img.decode();
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const ctx = canvas.getContext('2d');
    ctx.drawImage(img, 0, 0);
    return Array.from(ctx.getImageData(0, 0, width, height).data);
  }, { b64: png.toString('base64'), width, height });
}

const img = (src, size, style = '') => `<img src="${src}" width="${size}" height="${size}" style="display:block;${style}">`;

async function main() {
  mkdirSync(GENERATED, { recursive: true });
  mkdirSync(INSTALLER, { recursive: true });
  mkdirSync(path.join(BRAND, 'source'), { recursive: true });
  writeFileSync(path.join(BRAND, 'source', 'mark.svg'), markSvg());
  writeFileSync(path.join(BRAND, 'source', 'app-icon.svg'), paperIcon('tile'));
  // The same drawing for the mark that moves while recording on iOS (the desktop's comes from
  // mark.svg: `bun run mark` in desktop/)
  const note = '// GENERATED by scripts/brand-assets.mjs from brand-mark.mjs. Do not edit by hand.';
  writeFileSync(path.resolve(IOS, '..', 'MarkShape.swift'), `${note}\nimport CoreGraphics\n\nlet markLeaf = "${LEAF}"\nlet markWave = "${WAVE}"\nlet markWaveWidth: CGFloat = ${WAVE_WIDTH}\n`);
  const swift = (name, list) => `let ${name} = [\n${list.map((d) => `    "${d}",\n`).join('')}]\n`;
  writeFileSync(path.resolve(IOS, '..', 'DrawingShapes.swift'), `${note}\n\nlet sprigStem = "${SPRIG_STEM}"\n${swift('sprigLeaves', SPRIG_LEAVES)}let drawnUnderline = "${UNDERLINE}"\n${swift('paperHills', HILLS)}`);
  const browser = await chromium.launch();
  const page = await browser.newPage();

  const icon = async (shape, n) => {
    await render(page, img(dataUrl(paperIcon(shape, n <= 32)), n), n, n);
    return page.screenshot({ omitBackground: true });
  };
  writeFileSync(path.join(GENERATED, 'app-icon.png'), await icon('tile', 1024));
  for (const n of [16, 32, 64, 256]) writeFileSync(path.join(GENERATED, `preview-${n}.png`), await icon('tile', n));
  for (const [name, n] of [['32x32', 32], ['128x128', 128], ['128x128@2x', 256]]) writeFileSync(path.join(ICONS, `${name}.png`), await icon('tile', n));
  const pictures = [];
  for (const size of [16, 24, 32, 48, 64, 256]) pictures.push({ size, png: await icon('tile', size) });
  writeFileSync(path.join(ICONS, 'icon.ico'), encodeIco(pictures));
  // Apple's own margin round the tile, so macOS fits it to its shape; only a Mac can pack it
  if (process.platform === 'darwin') {
    const dir = mkdtempSync(path.join(tmpdir(), 'chatterleaf-icon-'));
    const set = path.join(dir, 'icon.iconset');
    mkdirSync(set);
    for (const n of [16, 32, 128, 256, 512]) {
      writeFileSync(path.join(set, `icon_${n}x${n}.png`), await icon('mac', n));
      writeFileSync(path.join(set, `icon_${n}x${n}@2x.png`), await icon('mac', 2 * n));
    }
    execFileSync('iconutil', ['-c', 'icns', set, '-o', path.join(ICONS, 'icon.icns')]);
    rmSync(dir, { recursive: true });
  } else console.log('icon.icns not written: that needs a Mac');

  await render(page, img(MARK, 512), 512, 512);
  await page.screenshot({ path: path.join(IOS, 'Mark.imageset', 'mark.png'), omitBackground: true });

  // iOS refuses an icon with transparency, so this one is drawn on an opaque page
  await render(page, img(dataUrl(paperIcon('square')), 1024), 1024, 1024);
  await page.screenshot({ path: path.join(IOS, 'AppIcon.appiconset', 'AppIcon.png') });

  // Header: cream with the mark at the right, no text (NSIS draws its own title)
  await render(page, `<div style="width:150px;height:57px;background:${PAPER};position:relative">
    <div style="position:absolute;right:6px;top:3px">${img(MARK, 51)}</div></div>`, 150, 57);
  writeFileSync(path.join(INSTALLER, 'header.bmp'), encodeBmp(150, 57, await pixels(page, 150, 57)));

  // Sidebar: cream with the mark in the lower half and generous empty space above
  await render(page, `<div style="width:164px;height:314px;background:${PAPER};position:relative">
    <div style="position:absolute;left:22px;bottom:40px">${img(MARK, 120)}</div></div>`, 164, 314);
  writeFileSync(path.join(INSTALLER, 'sidebar.bmp'), encodeBmp(164, 314, await pixels(page, 164, 314)));

  await browser.close();
  console.log('brand assets written: the app icons, previews, the mark for iPhone and iPad, installer header and sidebar');
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) await main();
