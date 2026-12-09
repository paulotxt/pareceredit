import { defineConfig } from "@playwright/test";

// End-to-end tests run against the web build, with the Tauri IPC simulated.
export default defineConfig({
  testDir: "./e2e",
  timeout: 60_000,
  // One test at a time: two of them measure frame times and long tasks, and
  // must not compete for the processor.
  workers: 1,
  reporter: [["list"]],
  use: { baseURL: "http://localhost:4173", channel: "msedge" },
  webServer: {
    command: "pnpm build && pnpm preview --port 4173 --strictPort",
    url: "http://localhost:4173",
    reuseExistingServer: true,
    timeout: 180_000,
  },
});
