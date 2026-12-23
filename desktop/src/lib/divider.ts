// The divider beside the live transcript (plan AE5b): how much of the width the transcript
// takes, kept on this computer. Plain functions so they can be unit tested.

export const SHARE_KEY = 'chatterleaf.recording.transcriptShare';
/** The transcript's share of the width, in percent */
export const DEFAULT_SHARE = 58;
export const LEAST_SHARE = 30;
export const MOST_SHARE = 75;
/** One arrow key press */
export const STEP = 5;

type Store = Pick<Storage, 'getItem' | 'setItem'>;
const local = (): Store | null => (typeof window === 'undefined' ? null : window.localStorage);

export function clampShare(n: number): number {
  if (!Number.isFinite(n)) return DEFAULT_SHARE;
  return Math.round(Math.min(MOST_SHARE, Math.max(LEAST_SHARE, n)));
}

export function readShare(store: Store | null = local()): number {
  try {
    const v = store?.getItem(SHARE_KEY);
    return v == null ? DEFAULT_SHARE : clampShare(Number(v));
  } catch {
    return DEFAULT_SHARE;
  }
}

export function keepShare(n: number, store: Store | null = local()): void {
  try {
    store?.setItem(SHARE_KEY, String(clampShare(n)));
  } catch {
    // Kept for this window only
  }
}

/** The share for a pointer at `x` in a row from `left` that is `width` wide */
export function shareAt(x: number, left: number, width: number): number {
  return width > 0 ? clampShare(((x - left) / width) * 100) : DEFAULT_SHARE;
}

/** The share after a key press, or null for a key the divider does not use */
export function shareForKey(share: number, key: string): number | null {
  switch (key) {
    case 'ArrowLeft':
      return clampShare(share - STEP);
    case 'ArrowRight':
      return clampShare(share + STEP);
    case 'Home':
      return LEAST_SHARE;
    case 'End':
      return MOST_SHARE;
    default:
      return null;
  }
}
