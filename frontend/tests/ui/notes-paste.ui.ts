import { expect, test } from '@playwright/test';
import path from 'node:path';

const MOCK = path.join(__dirname, 'mock-tauri.js');

test('text pasted into My notes keeps its formatting and never runs what is hidden in it', async ({ page }) => {
  await page.addInitScript({ path: MOCK });
  await page.goto('/meeting-details?id=meeting-1');
  await page.getByRole('tab', { name: 'My notes' }).click();
  const editor = page.locator('[contenteditable="true"]').first();
  await expect(editor).toBeVisible();
  await editor.click();
  await page.keyboard.type('Before');
  await page.keyboard.press('Enter');

  const paste = (html: string, text: string) => editor.evaluate((element, data) => {
    const clipboardData = new DataTransfer();
    clipboardData.setData('text/html', data.html);
    clipboardData.setData('text/plain', data.text);
    element.dispatchEvent(new ClipboardEvent('paste', { clipboardData, bubbles: true, cancelable: true }));
  }, { html, text });

  await paste('<p>The pond is <strong>ready</strong></p><ul><li>Bring boots</li><li>Bring a net</li></ul>', 'The pond is ready');
  await expect(editor.locator('strong', { hasText: 'ready' })).toHaveCount(1);
  for (const line of ['Bring boots', 'Bring a net']) {
    await expect(editor.locator('[data-content-type="bulletListItem"]', { hasText: line })).toHaveCount(1);
  }

  await paste(
    '<p>Harmless words<img src="x" onerror="window.__ran = true"><a href="javascript:window.__ran = true">link</a></p><script>window.__ran = true</script>',
    'Harmless words',
  );
  await expect(editor).toContainText('Harmless words');
  await expect(editor).toContainText('Before');
  await expect(editor.locator('script, [onerror], a[href^="javascript:"]')).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => (window as unknown as { __ran?: boolean }).__ran)).toBeUndefined();
});
