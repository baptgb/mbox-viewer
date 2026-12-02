#!/usr/bin/env node
// Captures the README screenshots from the demo (mock) interface.
// Usage: start the UI first (`npx vite --port 1420`), then
//   NODE_PATH=/opt/homebrew/lib/node_modules node scripts/screenshots.cjs [http://localhost:1420]
// Output: docs/screenshots/{main,search,tags-folders,dark}.png (1280x820, en-US).
const path = require("node:path");
const fs = require("node:fs");
const { chromium } = require("@playwright/test");

const base = process.argv[2] || "http://localhost:1420";
const out = path.join(__dirname, "..", "docs", "screenshots");
fs.mkdirSync(out, { recursive: true });

async function page(browser, scheme) {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 820 },
    deviceScaleFactor: 2,
    locale: "en-US",
    timezoneId: "Europe/London",
    colorScheme: scheme,
  });
  const p = await context.newPage();
  await p.goto(base);
  await p.getByTestId("message-row").first().waitFor();
  return { context, p };
}

(async () => {
  const browser = await chromium.launch();

  // 1. Inbox with a message open (light).
  let { context, p } = await page(browser, "light");
  await p.getByTestId("message-row").nth(2).click();
  await p.getByTestId("message-view").waitFor();
  await p.waitForTimeout(400);
  await p.screenshot({ path: path.join(out, "main.png") });

  // 2. Search with operators and highlighted results.
  await p.getByTestId("search-input").fill("from:olivia mockups has:attachment");
  await p.getByTestId("search-input").press("Enter");
  await p.getByTestId("result-count").waitFor();
  await p.waitForTimeout(400);
  await p.getByTestId("message-row").first().click();
  await p.waitForTimeout(400);
  await p.screenshot({ path: path.join(out, "search.png") });

  // 3. Context menu with the Tags submenu, tags and folders in the sidebar.
  await p.getByTestId("search-input").fill("");
  await p.getByTestId("search-input").press("Enter");
  await p.waitForTimeout(400);
  await p.getByTestId("message-row").nth(1).click({ button: "right" });
  await p.getByTestId("menu-tags").click();
  await p.waitForTimeout(300);
  await p.screenshot({ path: path.join(out, "tags-folders.png") });
  await context.close();

  // 4. Dark theme.
  ({ context, p } = await page(browser, "dark"));
  await p.getByTestId("message-row").nth(4).click();
  await p.getByTestId("message-view").waitFor();
  await p.waitForTimeout(400);
  await p.screenshot({ path: path.join(out, "dark.png") });
  await context.close();

  await browser.close();
  console.log(`Screenshots written to ${out}`);
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
