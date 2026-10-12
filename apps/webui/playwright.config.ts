import { defineConfig } from "@playwright/test";
import path from "node:path";

// Browser e2e: stable Google Chrome → real btb-server (Rust) → wiremock fake Bilibili on 127.0.0.1.
// Nothing here talks to the internet; the page also aborts any non-loopback request (see e2e/fixtures.ts).
const root = path.resolve(import.meta.dirname, "../..");
const MOCK = "http://127.0.0.1:18911";
const APP = "http://127.0.0.1:18910";
const dataDir = path.join(import.meta.dirname, "test-results", `e2e-data-${Date.now()}`);
const cargoEnv = {
  CARGO_HOME: process.env.CARGO_HOME ?? path.resolve(root, "../../../.cache/cargo-home"),
};

export default defineConfig({
  testDir: "e2e",
  fullyParallel: false,
  workers: 1,
  timeout: 60_000,
  reporter: [["list"]],
  use: { baseURL: APP, channel: "chrome", colorScheme: "dark", trace: "retain-on-failure" },
  webServer: [
    {
      command: "cargo run -q -p bili-testkit --bin btb-mock-bilibili -- 18911",
      cwd: root,
      url: `${MOCK}/x/web-interface/nav`,
      env: cargoEnv,
      timeout: 300_000,
      reuseExistingServer: false,
    },
    {
      command: "cargo run -q -p btb-server",
      cwd: root,
      url: `${APP}/api/health`,
      timeout: 300_000,
      reuseExistingServer: false,
      env: {
        ...cargoEnv,
        BTB_BIND: "127.0.0.1:18910",
        BTB_DATA_DIR: dataDir,
        BTB_WEB_DIST: path.join(import.meta.dirname, "dist"),
        BTB_SHOW_BASE: MOCK,
        BTB_PASSPORT_BASE: MOCK,
        BTB_API_BASE: MOCK,
        BTB_MALL_BASE: MOCK,
        BTB_NOTIFY_BASE: MOCK,
        BTB_RELEASES_URL: `${MOCK}/repos/releases`,
        BTB_NTP_SERVERS: "none",
      },
    },
  ],
});
