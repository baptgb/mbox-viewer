#!/usr/bin/env node
// Captures screenshots from the demo (mock) interface.
// Usage: start the UI first (`npx vite --port 1420`), then
//   NODE_PATH=/opt/homebrew/lib/node_modules node scripts/screenshots.cjs [readme|docs] [http://localhost:1420]
// readme (default): docs/screenshots/{main,search,tags-folders,dark}.png (1280x820, en-US).
// docs: site/docs/img/*.png for the website documentation (1280x820, light, en-US, plus the
//   Settings captures in fr-FR with an "-fr" suffix). See captureDocs() for the list.
const path = require("node:path");
const fs = require("node:fs");
const { chromium } = require("@playwright/test");

const args = process.argv.slice(2);
const mode = args[0] === "docs" || args[0] === "readme" ? args.shift() : "readme";
const base = args[0] || "http://localhost:1420";
const out = path.join(__dirname, "..", "docs", "screenshots");

async function page(browser, scheme, locale = "en-US") {
  const context = await browser.newContext({
    viewport: { width: 1280, height: 820 },
    deviceScaleFactor: 2,
    locale,
    timezoneId: "Europe/London",
    colorScheme: scheme,
  });
  const p = await context.newPage();
  await p.goto(base);
  await p.getByTestId("message-row").first().waitFor();
  return { context, p };
}

// ---------------------------------------------------------------------------------------------
// Documentation captures (site/docs/img/), used by the pages under site-src/docs/.

const docsOut = path.join(__dirname, "..", "site", "docs", "img");

async function shot(p, name, options = {}) {
  await p.evaluate(() => document.fonts.ready);
  const target = options.element || p;
  await target.screenshot({ path: path.join(docsOut, name), animations: "disabled", caret: "hide" });
  console.log(`  ${name}`);
}

/** Opens Settings and waits for the panel. */
async function openSettings(p) {
  await p.getByTestId("settings-button").click();
  await p.getByTestId("settings-dialog").waitFor();
}

/** Settings scrolled to the MCP section, with the server on and the first mailbox shared. */
async function settingsMcp(p, name) {
  await openSettings(p);
  const section = p.getByTestId("mcp-section");
  await section.getByTestId("mcp-enable").getByRole("checkbox").check();
  await section.getByTestId("mcp-mailbox").first().getByRole("checkbox").check();
  await section.getByTestId("mcp-token").waitFor();
  await p.getByTestId("mcp-export-bundle").waitFor({ state: "visible" });
  await p.waitForFunction(() => {
    const b = document.querySelector('[data-testid="mcp-export-bundle"]');
    return b && !b.disabled;
  });
  await section.evaluate((el) => {
    el.scrollIntoView({ block: "start" });
    // leave room above the section so that its legend is not cut
    let box = el.parentElement;
    while (box && box.scrollHeight <= box.clientHeight) box = box.parentElement;
    if (box) box.scrollTop -= 24;
  });
  await shot(p, name);
}

async function captureDocs(browser) {
  fs.mkdirSync(docsOut, { recursive: true });

  // English, light theme.
  let { context, p } = await page(browser, "light");

  await settingsMcp(p, "settings-mcp.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("settings-dialog").waitFor({ state: "detached" });

  await openSettings(p);
  await shot(p, "settings-language.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("settings-dialog").waitFor({ state: "detached" });

  // Reading pane: a message with an attachment open on the right.
  await p.getByTestId("message-row").nth(2).click();
  await p.getByTestId("message-view").waitFor();
  await shot(p, "reading-pane.png");

  // Sidebar alone: mailboxes, Gmail labels, tags and virtual folders.
  await shot(p, "sidebar.png", { element: p.locator("nav.sidebar") });

  // Tag picker, opened with the t shortcut on the selected message.
  await p.getByTestId("message-row").nth(1).click();
  await p.getByTestId("message-list").focus();
  await p.keyboard.press("t");
  await p.getByTestId("tag-picker").waitFor();
  await shot(p, "tag-picker.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("tag-picker").waitFor({ state: "detached" });

  // Row context menu with the Tags submenu.
  await p.getByTestId("message-row").nth(1).click({ button: "right" });
  await p.getByTestId("menu-tags").click();
  await p.getByTestId("menu-tag-option").first().waitFor();
  await shot(p, "context-menu.png");
  await p.keyboard.press("Escape");
  await p.keyboard.press("Escape");
  await p.getByTestId("context-menu").waitFor({ state: "detached" });

  // Advanced search popover, with the From field filled in.
  await p.locator("[data-advanced-toggle]").click();
  const adv = p.getByTestId("advanced-search");
  await adv.waitFor();
  // fields in order: From, To, Subject, Has the words, Doesn't have
  await adv.locator("input[type=text]").nth(0).fill("olivia");
  await adv.locator("input[type=text]").nth(3).fill("mockups");
  await shot(p, "advanced-search.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("advanced-search").waitFor({ state: "detached" });

  // "Save to folder" menu after a search.
  await p.getByTestId("search-input").fill("from:olivia");
  await p.getByTestId("search-input").press("Enter");
  await p.getByTestId("result-count").waitFor();
  await p.getByTestId("save-to-folder").click();
  await p.getByTestId("save-folder-new").waitFor();
  await shot(p, "save-to-folder.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("save-folder-new").waitFor({ state: "detached" });

  // Search and shortcut help.
  await p.getByTestId("search-input").fill("");
  await p.getByTestId("search-input").press("Enter");
  await p.getByTestId("help-button").click();
  await p.getByTestId("help-dialog").waitFor();
  await shot(p, "help-dialog.png");
  await context.close();

  // French Settings captures.
  ({ context, p } = await page(browser, "light", "fr-FR"));
  await settingsMcp(p, "settings-mcp-fr.png");
  await p.keyboard.press("Escape");
  await p.getByTestId("settings-dialog").waitFor({ state: "detached" });
  await openSettings(p);
  await shot(p, "settings-language-fr.png");
  await context.close();

  console.log(`Documentation screenshots written to ${docsOut}`);
}

async function captureReadme(browser) {
  fs.mkdirSync(out, { recursive: true });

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
  console.log(`Screenshots written to ${out}`);
}

(async () => {
  const browser = await chromium.launch();
  if (mode === "docs") await captureDocs(browser);
  else await captureReadme(browser);
  await browser.close();
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
