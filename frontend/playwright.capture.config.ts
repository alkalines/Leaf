import { defineConfig } from "@playwright/test"

/// The screenshot capture, which is a review tool rather than a test.
///
/// It needs a panel nobody has registered on yet, so it cannot share a run with
/// the flow suite: that one has already created the first account, and a second
/// account would not be the administrator. `scripts/capture-screens.sh` starts
/// the clean stack and runs this file.
export default defineConfig({
  testDir: "./e2e",
  testMatch: "screenshots.spec.ts",
  workers: 1,
  use: {
    baseURL: process.env.E2E_FRONT_URL ?? "http://localhost:5173",
  },
})
