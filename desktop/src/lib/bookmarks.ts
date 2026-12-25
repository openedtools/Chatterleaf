// Where a meeting's bookmarks are. A bookmark is a line in the notes, "- Bookmark at 5:12", written
// by this app and by the iPhone and iPad (05:12), so taking the line out of the notes takes the
// bookmark away everywhere. The same rules as the iPhone's Bookmarks.swift.

/** The bookmarks written in these notes, in seconds, earliest first */
export function bookmarkTimes(notes: string | null | undefined): number[] {
  const times = new Set<number>();
  for (const line of (notes ?? '').split(/\r?\n/)) {
    const m = /^\s*[-*] Bookmark at (?:(\d{1,2}):)?(\d{1,2}):(\d{2})\s*$/.exec(line);
    if (m) times.add(Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3]));
  }
  return [...times].sort((a, b) => a - b);
}

/** The bookmarks by the line that was being said, or the first line for one made before anybody spoke.
 *  The times are whole seconds, so a line begun within that second counts. */
export function bookmarksByLine(times: number[], lines: { id: string; start: number | null }[]): Map<string, number[]> {
  const out = new Map<string, number[]>();
  if (lines.length === 0) return out;
  for (const time of times) {
    const line = lines.findLast((l) => l.start !== null && l.start < Math.floor(time) + 1) ?? lines[0];
    out.set(line.id, [...(out.get(line.id) ?? []), time]);
  }
  return out;
}
