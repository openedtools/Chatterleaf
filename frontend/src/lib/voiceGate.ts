// How much someone is speaking, 0 to 1, over the room's own noise (plan PAD11). A port of the
// iPhone's VoiceGate (ios/Quire/Recorder.swift), so both apps' leaf lines answer a voice alike: the
// noise floor follows quieter readings at once and louder ones only slowly, and only what stands
// well above it counts. Rises quickly with a word, falls back within about half a second at 12
// readings a second.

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

/**
 * The desktop's recording level (`api_recording_level`, sqrt(6 x RMS) so speech reads about 0.5)
 * back on a linear, peak-like scale like the iPhone's sample peak: level squared is 6 x RMS, and
 * speech peaks are about 4 x RMS, so ordinary speech comes to about 0.2 and a quiet room to 0.02.
 */
export function peakFromLevel(level: number): number {
  const l = Number.isFinite(level) ? Math.min(Math.max(level, 0), 1) : 0;
  return ((l * l) / 6) * 4;
}
