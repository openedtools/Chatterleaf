import { describe, expect, test } from 'bun:test';
import { peakFromLevel, VoiceGate } from '../../src/lib/voiceGate';

describe('the leaf line hears a voice, not the room (PAD11)', () => {
  test('room noise stays flat, a word lifts it, and it settles again', () => {
    const gate = new VoiceGate();
    // A steady room hum, 0.03 give or take 0.005, made up and repeatable
    for (let i = 0; i < 200; i++) gate.hear(0.03 + 0.005 * Math.sin(i * 1.7));
    expect(gate.voice).toBeLessThan(0.05);
    for (let i = 0; i < 4; i++) gate.hear(0.25);
    expect(gate.voice).toBeGreaterThan(0.5);
    for (let i = 0; i < 8; i++) gate.hear(0.03 + 0.005 * Math.sin(i * 1.7));
    expect(gate.voice).toBeLessThan(0.05);
  });

  test('silence stays exactly 0', () => {
    const gate = new VoiceGate();
    for (let i = 0; i < 50; i++) expect(gate.hear(0)).toBe(0);
  });

  test('the desktop level comes back on a peak-like scale', () => {
    expect(peakFromLevel(0)).toBe(0);
    expect(peakFromLevel(Number.NaN)).toBe(0);
    expect(peakFromLevel(0.5)).toBeCloseTo(0.1667, 3);
    expect(peakFromLevel(2)).toBeCloseTo(2 / 3, 5);
  });
});
