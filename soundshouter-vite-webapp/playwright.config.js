// End-to-end tests: real soundshouter server (embedded web app, embedded MQTT broker)
// with a temporary HOME, config and seeded database. Run with `npm run e2e`.
import { defineConfig } from '@playwright/test'
import { existsSync } from 'node:fs'

// Use the system Chromium if present (no browser download needed);
// override with PW_CHROMIUM=/path/to/chrome or PW_CHROMIUM= (empty) for Playwright's own.
const chromium = process.env.PW_CHROMIUM ?? (existsSync('/usr/bin/chromium') ? '/usr/bin/chromium' : undefined)

export default defineConfig({
  testDir: './e2e',
  globalSetup: './e2e/global-setup.js',
  globalTeardown: './e2e/global-teardown.js',
  fullyParallel: false,
  workers: 1, // one shared server instance
  timeout: 20_000,
  reporter: [['list']],
  use: {
    baseURL: process.env.E2E_BASE_URL,
    trace: 'off',
    launchOptions: chromium ? { executablePath: chromium } : {},
  },
  projects: [{ name: 'chromium', use: { browserName: 'chromium', viewport: { width: 1280, height: 900 } } }],
})
