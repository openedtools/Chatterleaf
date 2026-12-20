import { defineConfig } from '@playwright/test';

// UI tests run the pages in a browser with the app's core stood in by tests/ui/mock-core.ts, which
// answers from tests/fixtures/library.json: what the core returns for the sample library.
// PW_PORT runs the tests on another port, so two worktrees can test at once (3128 by default)
const port = Number(process.env.PW_PORT ?? 3128);

export default defineConfig({
  testDir: 'tests/ui',
  timeout: 60_000,
  expect: { timeout: 20_000 },
  workers: 1,
  use: {
    baseURL: `http://localhost:${port}`,
    viewport: { width: 1180, height: 760 },
    locale: 'en-US',
    timezoneId: 'UTC',
  },
  webServer: {
    command: port === 3128 ? 'bun run dev' : `bunx next dev --port ${port}`,
    url: `http://localhost:${port}`,
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
