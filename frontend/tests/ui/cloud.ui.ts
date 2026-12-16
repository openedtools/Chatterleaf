import { expect, test, type Page } from '@playwright/test';
import path from 'node:path';

// The cloud switch (spec F-MOD-5, AC-MOD-4, AC-QA-5), mocked Tauri core.
const MOCK = path.join(__dirname, 'mock-tauri.js');

type Call = [string, Record<string, unknown>];

/** Adds the cloud commands to the mock: off unless `allowed`, with an optional upgrade notice. */
async function open(page: Page, url: string, cloud: { allowed: boolean; notice: string | null }) {
  await page.addInitScript({ path: MOCK });
  await page.addInitScript((initial) => {
    const state = { ...initial };
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    internals.invoke = async (cmd, args = {}) => {
      const result = await base(cmd, args);
      if (cmd === 'api_cloud_status') return { ...state };
      if (cmd === 'api_set_cloud_allowed') {
        state.allowed = Boolean(args.allowed);
        state.notice = null;
        return { ...state };
      }
      if (cmd === 'api_cloud_dismiss_notice') state.notice = null;
      return result;
    };
  }, cloud);
  await page.goto(url);
  await page.waitForLoadState('networkidle');
  await page.waitForTimeout(800);
}

const named = async (page: Page, cmd: string) =>
  (await page.evaluate(() => (window as unknown as { __mockArgs: Call[] }).__mockArgs)).filter(([c]) => c === cmd);

async function privacyTab(page: Page) {
  await page.getByRole('tab', { name: 'Privacy' }).click();
  return page.getByRole('switch', { name: 'Allow sending data to cloud services' });
}

test('turning cloud services on asks once and names what is sent; Cancel changes nothing', async ({ page }) => {
  await open(page, '/settings', { allowed: false, notice: null });
  const toggle = await privacyTab(page);
  await expect(toggle).not.toBeChecked();

  await toggle.click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText('Allow sending data to cloud services?')).toBeVisible();
  await expect(dialog.getByText(/send the meeting transcript and your notes to the provider you choose/)).toBeVisible();
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(toggle).not.toBeChecked();
  expect(await named(page, 'api_set_cloud_allowed')).toHaveLength(0);

  await toggle.click();
  await page.getByRole('dialog').getByRole('button', { name: 'Allow' }).click();
  await expect(toggle).toBeChecked();
  expect((await named(page, 'api_set_cloud_allowed')).at(-1)?.[1]).toEqual({ allowed: true });
});

test('turning cloud services off needs no confirmation', async ({ page }) => {
  await open(page, '/settings', { allowed: true, notice: null });
  const toggle = await privacyTab(page);
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await expect(toggle).not.toBeChecked();
  expect((await named(page, 'api_set_cloud_allowed')).at(-1)?.[1]).toEqual({ allowed: false });
});

test('an upgrade that kept cloud services on says so once, with one click to turn them off', async ({ page }) => {
  await open(page, '/', { allowed: true, notice: 'Anthropic Claude' });
  await expect(page.getByText(/already sent summaries to Anthropic Claude/)).toBeVisible();
  await page.getByRole('button', { name: 'Turn off' }).click();
  expect((await named(page, 'api_set_cloud_allowed')).at(-1)?.[1]).toEqual({ allowed: false });
});

async function providerOptions(page: Page) {
  await page.getByRole('tab', { name: 'Models' }).click();
  await page.waitForTimeout(500);
  await page.getByRole('combobox').filter({ hasText: /Built-in AI|Ollama|Claude|OpenAI|Gemini|Groq|OpenRouter|Custom/ }).first().click();
  return page.getByRole('option', { name: /Gemini: sends the transcript to Google/ });
}

test('Gemini is a cloud provider: listed, but not selectable while cloud services are off (Q1)', async ({ page }) => {
  await open(page, '/settings', { allowed: false, notice: null });
  const gemini = await providerOptions(page);
  await expect(gemini).toBeVisible();
  await expect(gemini).toHaveAttribute('aria-disabled', 'true');
});

test('with cloud services on, Gemini can be chosen and asks for a key (Q1)', async ({ page }) => {
  await open(page, '/settings', { allowed: true, notice: null });
  const gemini = await providerOptions(page);
  await gemini.click();
  await expect(page.getByRole('combobox').filter({ hasText: /^Gemini/ }).first()).toBeVisible();
  await expect(page.getByText(/gemini-2\.5-flash-lite/).first()).toBeVisible();
  await expect(page.getByLabel(/API key/i).first()).toBeVisible();
});

test('the cost guide shows the cost of an hour-long meeting, the cheapest model, the date and the free-tier note (Q2)', async ({ page }) => {
  await open(page, '/settings', { allowed: true, notice: null });
  await (await providerOptions(page)).click();
  const guide = page.getByTestId('cloud-cost-guide');
  await expect(guide).toContainText('About $0.002 for an hour-long meeting, the cheapest here. Prices checked 30 November 2026.');
  await expect(guide).toContainText("On Google's free tier, Google may use what you send to improve its products.");
  await guide.getByRole('button', { name: "Google's prices" }).click();
  expect((await named(page, 'open_external_url')).at(-1)?.[1]).toEqual({ url: 'https://aistudio.google.com/docs/pricing' });
  await page.screenshot({ path: path.join(__dirname, 'screenshots', `50-cost-guide-${test.info().project.name}.png`) });

  await page.getByRole('combobox').filter({ hasText: /^Gemini/ }).first().click();
  await page.getByRole('option', { name: /OpenAI: sends the transcript to OpenAI/ }).click();
  await expect(guide).toContainText('the cheapest here');
  await page.getByRole('combobox', { name: /gpt-5-nano/ }).or(page.getByRole('combobox').filter({ hasText: 'gpt-5-nano' })).first().click();
  await expect(page.getByRole('option', { name: /gpt-5-nano.*cheapest/ })).toBeVisible();
  await page.getByRole('option', { name: /^gpt-5-mini/ }).click();
  await expect(guide).toContainText('About $0.005 for an hour-long meeting. Cheapest here: gpt-5-nano, about $0.001.');
});

/** The Transcription engine picker on the Models tab, opened. */
async function transcriptionOptions(page: Page) {
  await page.getByRole('tab', { name: 'Models' }).click();
  await page.waitForTimeout(500);
  await page.getByRole('combobox').filter({ hasText: /Parakeet|Whisper|Soniox/ }).first().click();
  return page.getByRole('option', { name: /Soniox: sends audio to Soniox/ });
}

async function mockSonioxKey(page: Page, saved: boolean) {
  await page.addInitScript((initial) => {
    let saved = initial;
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__;
    const base = internals.invoke.bind(internals);
    internals.invoke = async (cmd, args = {}) => {
      if (cmd === 'api_soniox_key_saved') return saved;
      if (cmd === 'api_soniox_save_key') { saved = true; await base(cmd, { key: '(typed)' }); return null; }
      if (cmd === 'api_soniox_remove_key') { saved = false; }
      if (cmd === 'api_save_transcript_config') { await base(cmd, args); return { status: 'success' }; }
      return base(cmd, args);
    };
  }, saved);
}

test('with cloud services off, Soniox is listed but its key and switch are unavailable (Q3)', async ({ page }) => {
  await mockSonioxKey(page, false);
  await open(page, '/settings', { allowed: false, notice: null });
  await (await transcriptionOptions(page)).click();
  const panel = page.getByTestId('soniox-settings');
  await expect(panel.getByRole('status')).toContainText('Allow sending data to cloud services');
  await expect(panel.getByLabel('Soniox API key')).toBeDisabled();
  await expect(panel.getByRole('button', { name: 'Use Soniox for new recordings' })).toBeDisabled();
});

test('with cloud services on, a Soniox key is saved, Soniox is chosen, and the price sheet compares services (Q3)', async ({ page }) => {
  await mockSonioxKey(page, false);
  await open(page, '/settings', { allowed: true, notice: null });
  await (await transcriptionOptions(page)).click();
  const panel = page.getByTestId('soniox-settings');
  await expect(panel).toContainText('silence is not sent, but Soniox may count the whole time the connection is open');
  const use = panel.getByRole('button', { name: 'Use Soniox for new recordings' });
  await expect(use).toBeDisabled();

  await panel.getByLabel('Soniox API key').fill('test-key');
  await panel.getByRole('button', { name: 'Save key' }).click();
  await expect(panel.getByLabel('Soniox API key')).toHaveValue('');
  await expect(panel.getByRole('button', { name: 'Remove key' })).toBeVisible();
  // The key went to the core once and is not kept in the window
  expect(await named(page, 'api_soniox_save_key')).toHaveLength(1);

  await use.click();
  expect((await named(page, 'api_save_transcript_config')).at(-1)?.[1]).toEqual({ provider: 'soniox', model: 'stt-rt-v6', apiKey: null });

  await panel.getByText('Compare speech-to-text services').click();
  const table = panel.getByRole('table');
  await expect(table.getByRole('row', { name: /Soniox \(in Chatterleaf\) \$0\.12 \$0\.10 Included Never/ })).toBeVisible();
  await expect(table.getByRole('row', { name: /Groq Whisper Not offered \$0\.04/ })).toBeVisible();
  await expect(panel).toContainText('Prices checked 30 November 2026'.replace('Prices checked', 'prices checked'));
  await page.screenshot({ path: path.join(__dirname, 'screenshots', `51-soniox-${test.info().project.name}.png`), fullPage: true });
});
