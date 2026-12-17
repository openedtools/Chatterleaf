// A meeting's own leaf (plan PY1, PY2): the app's leaf with a vein drawn from the rhythm of the
// talk. iOS draws the same one (ios/VaultKit/Sources/VaultKit/MeetingLeaf.swift); both are tested
// with tests/fixtures/leaf.json.

export const LEAF_PARTS = 6;

/** A line of the transcript: when it was said, and its length in characters. */
export type SpokenLine = [start: number, end: number, characters: number];

/** How much was said in each sixth of the meeting, 0.2 to 1, or null when nothing was said. */
export function leafRhythm(lines: SpokenLine[]): number[] | null {
  const total = Math.max(0, ...lines.map(([start, end]) => Math.max(start, end)));
  const said = new Array<number>(LEAF_PARTS).fill(0);
  if (total <= 0) return null;
  const width = total / LEAF_PARTS;
  for (const [start, end, characters] of lines) {
    if (end <= start) {
      said[Math.min(LEAF_PARTS - 1, Math.max(0, Math.floor(start / width)))] += characters;
      continue;
    }
    for (let i = 0; i < LEAF_PARTS; i += 1) {
      const shared = Math.min(end, (i + 1) * width) - Math.max(start, i * width);
      if (shared > 0) said[i] += (characters * shared) / (end - start);
    }
  }
  return scaled(said);
}

/** The same from amounts already added up (the desktop's database does that). */
export function scaled(said: number[]): number[] | null {
  const [low, high] = [Math.min(...said), Math.max(...said)];
  if (high <= 0) return null;
  if (high - low < high * 0.02) return said.map(() => 0.6);
  return said.map((s) => 0.2 + (0.8 * (s - low)) / (high - low));
}

const START = [70, 332];
const END = [423, 248];

/** The vein on the leaf's 512 square: up and down around the line from the stem to the far side. */
export function leafVein(rhythm: number[] | null): string {
  const at = (t: number) => [START[0] + (END[0] - START[0]) * t, START[1] + (END[1] - START[1]) * t];
  const points = [START];
  (rhythm ?? []).forEach((share, i) => {
    const t = (i + 1) / (LEAF_PARTS + 1);
    const [x, y] = at(t);
    // Lower near the ends, where the leaf is narrow
    const height = share * 120 * (0.5 + 0.5 * Math.sin(Math.PI * t));
    points.push([x, i % 2 === 0 ? y - height : y + height * 0.6]);
  });
  points.push(END);
  const p = (i: number) => points[Math.max(0, Math.min(points.length - 1, i))];
  const n = (v: number) => (Math.round(v * 10) / 10).toFixed(1);
  let d = `M${n(START[0])} ${n(START[1])}`;
  for (let i = 0; i < points.length - 1; i += 1) {
    const [a, b, c, e] = [p(i - 1), p(i), p(i + 1), p(i + 2)];
    d += `C${n(b[0] + (c[0] - a[0]) / 6)} ${n(b[1] + (c[1] - a[1]) / 6)} ${n(c[0] - (e[0] - b[0]) / 6)} ${n(c[1] - (e[1] - b[1]) / 6)} ${n(c[0])} ${n(c[1])}`;
  }
  return d;
}

/** Colour tokens for folders in the order they were made; a meeting in no folder is the mark's. */
export const LEAF_COLOURS = ['--speaker-3-ink', '--speaker-2-ink', '--speaker-4-ink', '--speaker-8-ink'];

/** Behind an initial: the app's leaf colour is too light for small letters, so its darker one. */
export function personColour(folderId: string | null | undefined, folders: { id: string; created_at?: string }[]): string {
  const colour = leafColour(folderId, folders);
  return colour === '--mark' ? '--accent-strong' : colour;
}

export function leafColour(folderId: string | null | undefined, folders: { id: string; created_at?: string }[]): string {
  const order = [...folders].sort((a, b) => Date.parse(a.created_at ?? '') - Date.parse(b.created_at ?? '') || (a.id < b.id ? -1 : 1));
  const i = order.findIndex((f) => f.id === folderId);
  return i < 0 ? '--mark' : LEAF_COLOURS[i % LEAF_COLOURS.length];
}
