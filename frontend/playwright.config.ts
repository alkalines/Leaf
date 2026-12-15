import { defineConfig } from "@playwright/test"

/// The browser suite, run against the stack `just e2e` brings up.
///
/// The page is served by the Vite dev server, which proxies `/api` to the API
/// the recipe published. The API base is passed through so a run against a
/// different port needs no edit here.
export default defineConfig({
  testDir: "./e2e",
  // The screenshot capture needs a fresh panel, so it runs from its own config.
  testIgnore: "screenshots.spec.ts",
  // One flow, one browser: the suite drives the same panel the API suite just
  // exercised, so two workers would race for the one node.
  workers: 1,
  use: {
    baseURL: process.env.E2E_FRONT_URL ?? "http://localhost:5173",
  },
  webServer: process.env.E2E_NO_WEBSERVER
    ? undefined
    : {
        command: "bun run dev",
        url: "http://localhost:5173",
        reuseExistingServer: true,
        env: {
          E2E_API_URL: process.env.E2E_API_URL ?? "http://127.0.0.1:8080",
        },
      },
})
