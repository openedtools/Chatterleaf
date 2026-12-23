import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { encodeIco } from '../scripts/brand-assets.mjs';
import { paperIcon } from '../scripts/brand-icon.mjs';

const read = (p: string) => readFileSync(new URL(`../${p}`, import.meta.url));

describe('the paper app icon', () => {
  test('the saved drawing is the one the script draws', () => {
    expect(read('brand/source/app-icon.svg').toString().replace(/\r\n/g, '\n')).toBe(paperIcon('tile'));
  });

  test('the Windows icon holds every size, each where its entry says', () => {
    const png = Buffer.from('\x89PNG', 'latin1');
    const ico = encodeIco([{ size: 16, png }, { size: 256, png }]);
    expect([ico.readUInt16LE(4), ico[6], ico[22]]).toEqual([2, 16, 0]);
    expect(ico.subarray(ico.readUInt32LE(34)).toString('latin1')).toBe('\x89PNG');
    const real = read('desktop/src-tauri/icons/icon.ico');
    const sizes = Array.from({ length: real.readUInt16LE(4) }, (_, i) => real[6 + 16 * i] || 256);
    expect(sizes).toEqual([16, 24, 32, 48, 64, 256]);
  });

  test('the iPhone icon is 1024 square with no transparency, as Apple asks', () => {
    const png = read('ios/Quire/Assets.xcassets/AppIcon.appiconset/AppIcon.png');
    // Width, height and colour type (2 is colour without alpha) from the PNG's header
    expect([png.readUInt32BE(16), png.readUInt32BE(20), png[25]]).toEqual([1024, 1024, 2]);
  });
});
