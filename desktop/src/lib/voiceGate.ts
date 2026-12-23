// How much someone is speaking, 0 to 1, over the room's own noise. The iPhone's VoiceGate
// (ios/Quire/Recorder.swift), as the earlier desktop window also uses it, so every app's leaf line
// answers a voice alike: the noise floor follows quieter readings at once and louder ones only
// slowly, and only what stands well above it counts. Rises quickly with a word, falls back within
// about half a second at 12 readings a second. Fed the recording's peak (0 to 1) for each twelfth
// of a second, as the iPhone feeds it its sample peak.

export class VoiceGate {
  voice = 0;
  private floor: number | null = null;

  /** One reading, a peak-like loudness from 0 to 1; returns the new voice */
  hear(peak: number): number {
    const p = Number.isFinite(peak) ? Math.max(peak, 0) : 0;
    const low = this.floor ?? p;
    const floor = p < low ? p : low + (p - low) * 0.01;
    this.floor = floor;
    const over = Math.max(0, p - Math.max(floor * 2.5, 0.015));
    const target = Math.min(over * 8, 1);
    this.voice = target > this.voice ? this.voice + (target - this.voice) * 0.7 : this.voice * 0.55;
    if (this.voice < 0.01) this.voice = 0;
    return this.voice;
  }
}
