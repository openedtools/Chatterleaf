import { defineConfig } from '@playwright/test';

// UI tests run the pages in a browser with the app's core stood in by tests/ui/mock-core.ts, which
// answers from tests/fixtures/library.json: what the core returns for the sample library.
export default defineConfig({
  testDir: 'tests/ui',
  timeout: 60_000,
  expect: { timeout: 20_000 },
  workers: 1,
  use: {
    baseURL: 'http://localhost:3128',
    viewport: { width: 1180, height: 760 },
    locale: 'en-US',
    timezoneId: 'UTC',
  },
  webServer: {
    command: 'bun run dev',
    url: 'http://localhost:3128',
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
