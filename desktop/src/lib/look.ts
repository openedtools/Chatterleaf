// How the window looks, chosen in Settings, General: light, dark or as the system is; the text
// size; and less motion. Kept in the window's own storage and put on <html> before the first
// paint (BOOT runs in the page's head), so a dark window never flashes light. The theme key is
// the earlier app's, so its choice carries over.

export type Theme = 'system' | 'light' | 'dark';
export type TextSize = 'small' | 'normal' | 'large' | 'larger';
export type Motion = 'system' | 'reduce';

export const THEME_KEY = 'theme-preference';
export const TEXT_KEY = 'chatterleaf-text-size';
export const MOTION_KEY = 'chatterleaf-motion';

export const THEMES: Theme[] = ['system', 'light', 'dark'];
export const TEXT_SIZES: TextSize[] = ['small', 'normal', 'large', 'larger'];
export const MOTIONS: Motion[] = ['system', 'reduce'];

/** How much bigger the whole window's text is drawn */
export const ZOOM: Record<TextSize, number> = { small: 0.92, normal: 1, large: 1.12, larger: 1.25 };

export type Look = { theme: Theme; text: TextSize; motion: Motion };

/** A stored value, or the default when it is missing or unknown */
export function pick<T extends string>(stored: string | null | undefined, allowed: readonly T[], fallback: T): T {
  return allowed.includes(stored as T) ? (stored as T) : fallback;
}

export function readLook(storage: Pick<Storage, 'getItem'> | null): Look {
  const get = (k: string) => {
    try {
      return storage?.getItem(k) ?? null;
    } catch {
      return null;
    }
  };
  return { theme: pick(get(THEME_KEY), THEMES, 'system'), text: pick(get(TEXT_KEY), TEXT_SIZES, 'normal'), motion: pick(get(MOTION_KEY), MOTIONS, 'system') };
}

/** The attributes <html> carries for a look; none for the defaults */
export function attributes(look: Look): Record<string, string | null> {
  return {
    'data-theme': look.theme === 'system' ? null : look.theme,
    'data-text-size': look.text === 'normal' ? null : look.text,
    'data-motion': look.motion === 'reduce' ? 'reduce' : null,
  };
}

export function applyLook(look: Look, root: HTMLElement = document.documentElement) {
  for (const [name, value] of Object.entries(attributes(look))) {
    if (value === null) root.removeAttribute(name);
    else root.setAttribute(name, value);
  }
}

export function saveLook(look: Look) {
  try {
    localStorage.setItem(THEME_KEY, look.theme);
    localStorage.setItem(TEXT_KEY, look.text);
    localStorage.setItem(MOTION_KEY, look.motion);
  } catch {
    // Storage refused: the look still applies until the window closes
  }
  applyLook(look);
  window.dispatchEvent(new Event('look-changed'));
}

/** True when motion should be still: the system asks for it, or the person chose it here */
export function stillWanted(): boolean {
  if (typeof window === 'undefined') return false;
  return document.documentElement.getAttribute('data-motion') === 'reduce' || !!window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;
}

/** Runs in the page's head before anything is drawn. Plain script: no imports. */
export const BOOT = `(function(){try{var s=localStorage,r=document.documentElement;var t=s.getItem(${JSON.stringify(THEME_KEY)}),z=s.getItem(${JSON.stringify(TEXT_KEY)}),m=s.getItem(${JSON.stringify(MOTION_KEY)});if(t==='light'||t==='dark')r.setAttribute('data-theme',t);if(z==='small'||z==='large'||z==='larger')r.setAttribute('data-text-size',z);if(m==='reduce')r.setAttribute('data-motion','reduce');}catch(e){}})();`;
