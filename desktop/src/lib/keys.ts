// Keys and typing shared by the sidebar search and Settings' search

/** True on a Mac (Command keys), false elsewhere */
export function onMac(): boolean {
  return typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);
}

/** "Show in Explorer" on Windows, "Show in Finder" elsewhere */
export function showInFiles(): string {
  return typeof navigator !== 'undefined' && /Win/.test(navigator.platform) ? 'Show in Explorer' : 'Show in Finder';
}

/** The find shortcut: Command and F on a Mac (Control and F there moves along a line in a text field), Control and F elsewhere */
export function isFindKey(e: KeyboardEvent, mac = onMac()): boolean {
  if (e.altKey || e.key.toLowerCase() !== 'f') return false;
  return mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

/** The new meeting shortcut: Command and N on a Mac, Control and N elsewhere */
export function isNewKey(e: KeyboardEvent, mac = onMac()): boolean {
  if (e.altKey || e.shiftKey || e.key.toLowerCase() !== 'n') return false;
  return mac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

/** Scripts written without spaces, where one character is already a word (as the core counts them) */
const NO_SPACES = /[\u3040-\u30ff\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff\u1100-\u11ff\u3130-\u318f\uac00-\ud7af]/u;

/** Long enough to search for: two characters, or one in a script like Chinese */
export function longEnough(words: string): boolean {
  const chars = Array.from(words.replace(/\s+/g, ''));
  return chars.length >= 2 || (chars.length === 1 && NO_SPACES.test(chars[0]));
}
