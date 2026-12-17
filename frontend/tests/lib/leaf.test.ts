import { describe, expect, test } from 'bun:test';
import { leafColour, leafRhythm, leafVein, scaled, type SpokenLine } from '../../src/lib/leaf';
import fixture from '../fixtures/leaf.json';

describe("a meeting's leaf (PY1, PY2)", () => {
  test('the fixture iOS is tested with too', () => {
    const rhythm = leafRhythm(fixture.lines as SpokenLine[])!;
    rhythm.forEach((r, i) => expect(r).toBeCloseTo(fixture.rhythm[i], 5));
    expect(leafVein(rhythm)).toBe(fixture.vein);
  });
  test('nothing said is a plain vein; an even talk is an even one', () => {
    expect(leafRhythm([])).toBeNull();
    expect(scaled([0, 0, 0, 0, 0, 0])).toBeNull();
    expect(scaled([5, 5, 5, 5, 5, 5])).toEqual(new Array(6).fill(0.6));
    expect(leafVein(null).match(/C/g)).toHaveLength(1);
  });
  test('the busiest part is tallest and the quietest still shows', () => {
    const rhythm = leafRhythm([[0, 10, 10], [50, 60, 500]])!;
    expect(Math.max(...rhythm)).toBe(1);
    expect(rhythm[5]).toBe(1);
    expect(Math.min(...rhythm)).toBeCloseTo(0.2);
  });
  test('folders take colours in the order they were made, whatever order they are listed in', () => {
    const [a, b] = [{ id: 'z', created_at: '2026-01-01T00:00:00Z' }, { id: 'a', created_at: '2026-02-01T00:00:00Z' }];
    expect(leafColour('z', [b, a])).toBe(leafColour('z', [a, b]));
    expect(leafColour('z', [a, b])).not.toBe(leafColour('a', [a, b]));
    expect(leafColour(null, [a, b])).toBe('--mark');
  });
});
