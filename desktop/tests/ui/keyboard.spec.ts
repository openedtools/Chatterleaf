import { expect, test, type Page } from '@playwright/test';
import { mockCore } from './mock-core';
import { mockPeople } from './mock-people';

// Every page can be used from the keyboard alone (spec F-UI-8, NF-2): Tab moves through the
// page's controls, every control it lands on shows where the focus is and has a name, the focus is
// never lost to the page itself, and nothing on the page throws.

const PAGES: [string, string][] = [
  ['Home', '/'],
  ['a saved meeting', '/meeting/?id=meeting-pond-committee'],
  ['People', '/people/'],
  ['Promises', '/promises/'],
  ['Before you meet', '/promises/?view=before&with=person-lou'],
  ['Settings', '/settings/'],
  ['Settings, About', '/settings/?section=about'],
  ['the consent guide', '/consent/'],
];

type Stop = { tag: string; name: string; visible: boolean; ring: boolean };

/** Where the focus is now, and whether it shows */
const focused = (page: Page) =>
  page.evaluate((): Stop | null => {
    const el = document.activeElement as HTMLElement | null;
    if (!el || el === document.body || el === document.documentElement) return null;
    const box = el.getBoundingClientRect();
    // A text field may show its focus on the box around it (the search fields)
    const shows = (node: Element | null) => {
      if (!node) return false;
      const style = getComputedStyle(node);
      return (style.outlineStyle !== 'none' && parseFloat(style.outlineWidth) > 0) || style.boxShadow !== 'none';
    };
    const ring = shows(el) || (el.tagName === 'INPUT' && shows(el.parentElement));
    const labelled = el.getAttribute('aria-labelledby');
    const name = (
      el.getAttribute('aria-label') ??
      (labelled ? document.getElementById(labelled)?.textContent : null) ??
      (el.id ? document.querySelector(`label[for="${el.id}"]`)?.textContent : null) ??
      el.closest('label')?.textContent ??
      el.getAttribute('title') ??
      el.getAttribute('placeholder') ??
      el.textContent ??
      ''
    ).trim();
    return { tag: el.tagName.toLowerCase() + (el.className && typeof el.className === 'string' ? `.${el.className.split(' ')[0]}` : ''), name, visible: box.width > 0 && box.height > 0, ring };
  });

for (const [what, url] of PAGES) {
  test(`${what} is usable from the keyboard`, async ({ page }) => {
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await mockCore(page);
    if (url.startsWith('/promises')) await mockPeople(page);
    await page.goto(url);
    await expect(page.locator('main, [role="main"]').first()).toBeVisible();
    // Let the page settle so a late render does not move the focus
    await page.waitForLoadState('networkidle');

    const seen = new Set<string>();
    for (let i = 0; i < 30; i += 1) {
      await page.keyboard.press('Tab');
      const stop = await focused(page);
      // Past the page's last control the browser takes the focus (the app's window goes round)
      if (!stop && seen.size > 3) break;
      expect(stop, `Tab ${i + 1} on ${what} left the focus nowhere`).not.toBeNull();
      if (!stop) break;
      expect(stop.visible, `${stop.tag} "${stop.name}" on ${what} has the focus but cannot be seen`).toBe(true);
      expect(stop.ring, `${stop.tag} "${stop.name}" on ${what} shows no focus ring`).toBe(true);
      expect(stop.name, `${stop.tag} on ${what} has no name`).not.toBe('');
      seen.add(`${stop.tag}|${stop.name}`);
    }
    expect(seen.size, `Tab reached too few controls on ${what}`).toBeGreaterThan(3);
    // Shift+Tab goes back the way it came
    await page.keyboard.press('Shift+Tab');
    await page.keyboard.press('Shift+Tab');
    expect(await focused(page)).not.toBeNull();
    expect(errors).toEqual([]);
  });
}
