import type { PlaywrightTestConfig } from "@playwright/test";

// E2E sur le mode mock (hors Tauri). Serveur Vite dédié sur le port 1430
// (1420 est réservé à `tauri dev`).
// Pas d'import à l'exécution : @playwright/test peut être installé globalement (package "type": "module"
// → la résolution ESM ignore NODE_PATH ; e2e/package.json force CommonJS pour les specs).
// Variables optionnelles (scripts pw-*) : PW_HEADED=1, PW_SLOW_MO=ms, PW_VIDEO=1, PW_OUTPUT_DIR=dir.
const PORT = 1430;
const baseURL = process.env.PW_BASE_URL || `http://localhost:${PORT}`;
const headed = process.env.PW_HEADED === "1";
const slowMo = parseInt(process.env.PW_SLOW_MO || "0", 10);

const config: PlaywrightTestConfig = {
  testDir: "./e2e",
  outputDir: process.env.PW_OUTPUT_DIR || "test-results",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 1 : 0,
  reporter: "list",
  use: {
    baseURL,
    viewport: { width: 1280, height: 820 },
    screenshot: "only-on-failure",
    trace: process.env.PW_TRACE === "1" ? "on" : "retain-on-failure",
    video: process.env.PW_VIDEO === "1" ? { mode: "on", size: { width: 1280, height: 820 } } : "off",
    launchOptions: { headless: !headed, slowMo },
  },
  projects: [
    {
      name: "chromium-fr",
      grepInvert: /@en/,
      use: { browserName: "chromium", viewport: { width: 1280, height: 820 }, locale: "fr-FR" },
    },
    {
      name: "chromium-en",
      grep: /@en/,
      use: { browserName: "chromium", viewport: { width: 1280, height: 820 }, locale: "en-US" },
    },
  ],
  webServer: {
    command: `npx vite --port ${PORT} --strictPort`,
    url: `http://localhost:${PORT}`,
    reuseExistingServer: true,
    timeout: 60_000,
  },
};

export default config;
