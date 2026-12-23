// Tab stays inside a window that asks something, and the focus goes back where it was afterwards

import { useLayoutEffect, type RefObject } from 'react';

const REACHED = 'a[href], button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

export function useKeepFocus(box: RefObject<HTMLElement | null>, open = true): void {
  // As the window appears, not a moment later: a quick Tab would land behind it
  useLayoutEffect(() => {
    const el = box.current;
    if (!open || !el) return;
    const before = el.contains(document.activeElement) ? null : document.activeElement;
    if (before) el.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Tab') return;
      const all = Array.from(el.querySelectorAll<HTMLElement>(REACHED)).filter((x) => x.offsetParent !== null);
      const at = document.activeElement;
      const inside = el.contains(at) && at !== el;
      if (all.length === 0) {
        e.preventDefault();
        el.focus();
      } else if (e.shiftKey ? !inside || at === all[0] : !inside || at === all[all.length - 1]) {
        e.preventDefault();
        all[e.shiftKey ? all.length - 1 : 0].focus();
      }
    };
    document.addEventListener('keydown', onKey, true);
    return () => {
      document.removeEventListener('keydown', onKey, true);
      if (before instanceof HTMLElement && before.isConnected) before.focus();
    };
  }, [box, open]);
}
