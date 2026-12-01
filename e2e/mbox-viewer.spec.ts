import { test as base, expect, type Page } from "@playwright/test";

// E2E du frontend en mode mock (hors Tauri) : mailbox « Tous les messages » (45 messages).
// Chaque test vérifie en plus qu'aucune erreur console / exception de page n'a été émise.

const test = base.extend<{ consoleErrors: string[] }>({
  consoleErrors: [
    async ({ page }, use) => {
      const errors: string[] = [];
      page.on("console", (msg) => {
        if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
      });
      page.on("pageerror", (err) => errors.push(`pageerror: ${err.message}`));
      await use(errors);
      expect(errors, "aucune erreur console attendue").toEqual([]);
    },
    { auto: true },
  ],
});

const TOTAL = 45;

async function gotoApp(page: Page) {
  await page.goto("/");
  await expect(page.getByTestId("result-count")).toHaveText(/^45 messages$/);
}

async function search(page: Page, query: string) {
  const input = page.getByTestId("search-input");
  await input.fill(query);
  await input.press("Enter");
}

function rows(page: Page) {
  return page.getByTestId("message-row");
}

test.describe("Chargement initial", () => {
  test("affiche la mailbox, les libellés avec compteurs et 45 messages", async ({ page }) => {
    await gotoApp(page);

    const mailbox = page.getByTestId("sidebar-mailbox");
    await expect(mailbox).toHaveCount(1);
    await expect(mailbox).toContainText("Tous les messages");
    await expect(mailbox).toContainText(`${TOTAL} messages`);
    await expect(mailbox).toHaveAttribute("aria-current", "true");

    const sidebar = page.getByRole("navigation", { name: "Mailboxes" }).or(page.locator("nav.sidebar"));
    await expect(sidebar.getByRole("heading", { name: "Libellés" })).toBeVisible();
    const factures = page.locator(".lb-item", { hasText: "Factures" });
    await expect(factures.locator(".lb-name")).toHaveText("Factures");
    await expect(factures.locator(".lb-count")).toHaveText("5");
    await expect(page.locator(".lb-item", { hasText: "Famille" }).locator(".lb-count")).toHaveText(/^\d+$/);
    expect(await page.locator(".lb-item").count()).toBeGreaterThan(5);

    await expect(rows(page).first()).toBeVisible();
    expect(await rows(page).count()).toBeGreaterThan(5);
    await expect(page.getByTestId("reader-empty")).toBeVisible();
  });
});

test.describe("Recherche", () => {
  test("from:léa annecy has:attachment → 1 résultat surligné dans l'objet", async ({ page }) => {
    await gotoApp(page);
    await search(page, "from:léa annecy has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
    await expect(rows(page)).toHaveCount(1);
    const subject = rows(page).first().locator(".row-subject");
    await expect(subject).toContainText("Re: Weekend à Annecy");
    await expect(subject.locator("mark")).toHaveText(/^annecy$/i);
  });

  test("insensible à la casse et aux accents (LEA ANNECY)", async ({ page }) => {
    await gotoApp(page);
    await search(page, "from:LEA ANNECY has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
  });

  test("-from:léa exclut les messages de Léa", async ({ page }) => {
    await gotoApp(page);
    await search(page, "from:léa");
    await expect(page.getByTestId("result-count")).toHaveText(/^\d+ résultats?$/);
    const fromLea = parseInt((await page.getByTestId("result-count").innerText()).trim(), 10);
    expect(fromLea).toBeGreaterThan(0);

    await search(page, "-from:léa");
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL - fromLea} résultats`);
    await expect(rows(page).locator(".row-from").filter({ hasText: /^Léa Dubois$/ })).toHaveCount(0);
  });

  test('phrase exacte "match de foot"', async ({ page }) => {
    await gotoApp(page);
    await search(page, '"match de foot"');
    await expect(page.getByTestId("result-count")).toHaveText("2 résultats");
    await expect(rows(page)).toHaveCount(2);
    for (const row of await rows(page).all()) {
      await expect(row.locator(".row-subject")).toContainText(/Match de foot dimanche/);
    }
  });

  test("clic sur le libellé Factures remplit la requête ; requête vide restaure la liste", async ({ page }) => {
    await gotoApp(page);
    const factures = page.locator(".lb-item", { hasText: "Factures" });
    await factures.click();
    await expect(page.getByTestId("search-input")).toHaveValue("label:Factures");
    await expect(page.getByTestId("result-count")).toHaveText("5 résultats");
    await expect(factures).toHaveAttribute("aria-pressed", "true");

    await search(page, "");
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL} messages`);
    await expect(factures).toHaveAttribute("aria-pressed", "false");
  });

  test("bouton Effacer la recherche restaure la liste complète", async ({ page }) => {
    await gotoApp(page);
    await search(page, '"match de foot"');
    await expect(page.getByTestId("result-count")).toHaveText("2 résultats");
    await page.getByRole("button", { name: "Effacer la recherche" }).click();
    await expect(page.getByTestId("search-input")).toHaveValue("");
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL} messages`);
  });

  test("aucun résultat affiche l'état vide", async ({ page }) => {
    await gotoApp(page);
    await search(page, "zzzqqqxxxinexistant");
    await expect(page.getByTestId("result-count")).toHaveText("0 résultat");
    await expect(page.getByTestId("empty-results")).toBeVisible();
  });
});

test.describe("Lecture d'un message", () => {
  test("en-têtes, pièces jointes et fil de conversation", async ({ page }) => {
    await gotoApp(page);
    await search(page, "from:léa annecy has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
    await rows(page).first().click();

    const view = page.getByTestId("message-view");
    await expect(view).toBeVisible();
    await expect(view.getByRole("heading", { level: 1 })).toContainText("Re: Weekend à Annecy");
    const from = view.locator(".msg-field", { has: page.locator("dt", { hasText: /^De$/ }) });
    await expect(from.locator("dd")).toContainText("Léa Dubois");
    await expect(from.locator("dd")).toContainText("lea.dubois@gmail.com");
    await expect(view.locator(".msg-field", { has: page.locator("dt", { hasText: /^À$/ }) })).toBeVisible();
    await expect(view.locator(".msg-field", { has: page.locator("dt", { hasText: /^Date$/ }) }).locator("dd")).not.toBeEmpty();

    const atts = view.getByTestId("attachment");
    await expect(atts).toHaveCount(2);
    await expect(atts.nth(0)).toContainText("IMG_2041.jpg");
    await expect(atts.nth(1)).toContainText("IMG_2042.jpg");
    await expect(view.getByRole("heading", { name: "2 pièces jointes" })).toBeVisible();

    const thread = view.getByRole("region", { name: "Conversation (4 messages)" });
    await expect(thread).toBeVisible();
    await expect(thread.getByRole("button")).toHaveCount(4);
    await expect(thread.locator('[aria-current="true"]')).toHaveCount(1);

    // Clic sur le premier message du fil → ouvre le message d'origine.
    await thread.getByRole("button").first().click();
    await expect(view.getByRole("heading", { level: 1 })).toHaveText(/^Weekend à Annecy/);
    await expect(view.getByTestId("attachment")).toHaveCount(0);
  });

  test("navigation précédent/suivant et fermeture par Échap", async ({ page }) => {
    await gotoApp(page);
    await rows(page).nth(0).click();
    const view = page.getByTestId("message-view");
    const subject = view.getByRole("heading", { level: 1 });
    await expect(subject).toBeVisible();
    const first = await subject.innerText();

    const prev = view.getByRole("button", { name: "Message précédent (k)" });
    const next = view.getByRole("button", { name: "Message suivant (j)" });
    await expect(prev).toBeDisabled();
    await next.click();
    await expect(subject).not.toHaveText(first);
    const second = await subject.innerText();
    await expect(rows(page).nth(1)).toHaveAttribute("aria-selected", "true");
    await expect(rows(page).nth(1)).toContainText(second.replace(/\s+$/, "").slice(0, 10));

    await prev.click();
    await expect(subject).toHaveText(first);
    await expect(rows(page).nth(0)).toHaveAttribute("aria-selected", "true");

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("message-view")).toHaveCount(0);
    await expect(page.getByTestId("reader-empty")).toBeVisible();
  });

  test("afficher la source du message", async ({ page }) => {
    await gotoApp(page);
    await rows(page).first().click();
    const view = page.getByTestId("message-view");
    await view.getByTestId("toggle-source").click();
    await expect(view.getByTestId("message-source")).toContainText("Message-ID:");
    await view.getByTestId("toggle-source").click();
    await expect(view.getByTestId("message-source")).toHaveCount(0);
  });
});

test.describe("Clavier", () => {
  test("/ focalise la recherche ; ↓/Entrée ouvre un message ; Échap ferme", async ({ page }) => {
    await gotoApp(page);
    // Volet de lecture masqué : la sélection n'ouvre pas automatiquement le message.
    await page.getByTestId("toggle-reader").click();
    await expect(page.getByTestId("reader-empty")).toHaveCount(0);

    await page.keyboard.press("/");
    await expect(page.getByTestId("search-input")).toBeFocused();
    await page.keyboard.press("Escape"); // ferme les suggestions
    await page.keyboard.press("Escape"); // quitte le champ
    await expect(page.getByTestId("search-input")).not.toBeFocused();

    await page.keyboard.press("ArrowDown");
    await expect(rows(page).nth(0)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowDown");
    await expect(rows(page).nth(1)).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("message-view")).toHaveCount(0);

    const subject = (await rows(page).nth(1).locator(".row-subject").innerText()).trim();
    await page.keyboard.press("Enter");
    const view = page.getByTestId("message-view");
    await expect(view).toBeVisible();
    await expect(view.getByRole("heading", { level: 1 })).toHaveText(subject);
    await expect(page.getByTestId("message-list")).toHaveCount(0);

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("message-view")).toHaveCount(0);
    await expect(page.getByTestId("message-list")).toBeVisible();
  });

  test("ArrowDown avec le volet de lecture ouvre le message sélectionné", async ({ page }) => {
    await gotoApp(page);
    await page.keyboard.press("ArrowDown");
    await expect(rows(page).nth(0)).toHaveAttribute("aria-selected", "true");
    await expect(page.getByTestId("message-view")).toBeVisible();
    await page.keyboard.press("j");
    await expect(rows(page).nth(1)).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("k");
    await expect(rows(page).nth(0)).toHaveAttribute("aria-selected", "true");
  });
});

test.describe("Recherche avancée", () => {
  test("le formulaire construit la requête et lance la recherche", async ({ page }) => {
    await gotoApp(page);
    await page.getByRole("button", { name: "Recherche avancée" }).click();
    const adv = page.getByTestId("advanced-search");
    await expect(adv).toBeVisible();
    await expect(adv.getByLabel("De", { exact: true })).toBeFocused();

    await adv.getByLabel("De", { exact: true }).fill("léa");
    await adv.getByLabel("Contenant une pièce jointe").check();
    await expect(adv.getByTestId("advanced-query")).toHaveText("from:léa has:attachment");

    await adv.getByRole("button", { name: "Rechercher" }).click();
    await expect(adv).toHaveCount(0);
    await expect(page.getByTestId("search-input")).toHaveValue("from:léa has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
  });

  test("objet avec espaces mis entre guillemets ; Échap ferme le popover", async ({ page }) => {
    await gotoApp(page);
    await page.getByRole("button", { name: "Recherche avancée" }).click();
    const adv = page.getByTestId("advanced-search");
    await adv.getByLabel("Objet").fill("match de foot");
    await expect(adv.getByTestId("advanced-query")).toHaveText('subject:"match de foot"');
    await page.keyboard.press("Escape");
    await expect(adv).toHaveCount(0);
  });
});

test.describe("Tri", () => {
  test("le tri change l'ordre de la liste", async ({ page }) => {
    await gotoApp(page);
    const dates = async () =>
      Promise.all([0, 1, 2].map((i) => rows(page).nth(i).locator("time").getAttribute("datetime")));
    const firstId = await rows(page).first().getAttribute("data-id");
    const desc = await dates();
    expect(desc[0]! >= desc[1]! && desc[1]! >= desc[2]!).toBe(true);

    await page.getByTestId("sort-select").selectOption("date_asc");
    await expect(rows(page).first()).not.toHaveAttribute("data-id", firstId!);
    const asc = await dates();
    expect(asc[0]! <= asc[1]! && asc[1]! <= asc[2]!).toBe(true);
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL} messages`);

    await page.getByTestId("sort-select").selectOption("date_desc");
    await expect(rows(page).first()).toHaveAttribute("data-id", firstId!);
  });

  test("tri par pertinence sur une recherche", async ({ page }) => {
    await gotoApp(page);
    await search(page, "annecy");
    await expect(page.getByTestId("result-count")).toHaveText(/^\d+ résultats$/);
    await page.getByTestId("sort-select").selectOption("relevance");
    await expect(page.getByTestId("sort-select")).toHaveValue("relevance");
    await expect(rows(page).first().locator(".row-subject")).toContainText(/annecy/i);
  });
});

test.describe("Aide", () => {
  test("le dialogue d'aide s'ouvre (bouton et ?) et se ferme", async ({ page }) => {
    await gotoApp(page);
    await page.getByTestId("help-button").click();
    const dialog = page.getByRole("dialog", { name: "Opérateurs de recherche" });
    await expect(dialog).toBeVisible();
    await expect(dialog.getByRole("table")).toContainText("has:attachment");
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);

    await page.keyboard.press("?");
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Fermer" }).click();
    await expect(dialog).toHaveCount(0);
  });
});

test.describe("Ouverture d'une seconde mailbox", () => {
  test("Ouvrir → indexation simulée puis prête dans la barre latérale", async ({ page }) => {
    await gotoApp(page);
    await page.getByTestId("open-button").click();

    const mailboxes = page.getByTestId("sidebar-mailbox");
    await expect(mailboxes).toHaveCount(2);
    const archive = mailboxes.filter({ hasText: "Projets 2019" });
    await expect(archive).toHaveAttribute("data-status", "indexing");
    await expect(archive.getByRole("progressbar")).toBeVisible();
    await expect(archive).toHaveAttribute("aria-current", "true");
    await expect(page.getByTestId("indexing-panel")).toBeVisible();

    await expect(archive).toHaveAttribute("data-status", "ready", { timeout: 10_000 });
    await expect(archive).toContainText("18 messages");
    await expect(page.getByTestId("result-count")).toHaveText("18 messages");
    await expect(page.getByTestId("toast").filter({ hasText: "Projets 2019" })).toBeVisible();

    // Retour à la première mailbox.
    await mailboxes.filter({ hasText: "Tous les messages" }).click();
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL} messages`);
  });
});

test.describe("Thème sombre", () => {
  test.use({ colorScheme: "dark" });

  test("rendu sombre sans erreur console", async ({ page }) => {
    await gotoApp(page);
    expect(await page.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches)).toBe(true);
    const bg = await page.evaluate(() => {
      const el = document.querySelector(".app") ?? document.body;
      const pick = (e: Element | null): string => {
        while (e) {
          const c = getComputedStyle(e).backgroundColor;
          if (c && c !== "rgba(0, 0, 0, 0)" && c !== "transparent") return c;
          e = e.parentElement;
        }
        return getComputedStyle(document.documentElement).backgroundColor;
      };
      return pick(el);
    });
    const [r, g, b] = (bg.match(/[\d.]+/g) ?? []).map(Number);
    const luminance = 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
    expect(luminance, `fond attendu sombre, obtenu ${bg}`).toBeLessThan(80);

    await rows(page).first().click();
    await expect(page.getByTestId("message-view")).toBeVisible();
    await page.getByTestId("help-button").click();
    await expect(page.getByTestId("help-dialog")).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("dark.png") });
  });
});

test.describe("Smoke en-US @en", () => {
  test("interface en anglais : chargement, recherche, lecture, aide @en", async ({ page }) => {
    await page.goto("/");
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL} messages`);
    await expect(page.getByRole("heading", { name: "Labels" })).toBeVisible();
    await expect(page.getByTestId("sort-select").locator("option:checked")).toHaveText("Newest");

    await search(page, "from:léa annecy has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 result");
    await rows(page).first().click();
    const view = page.getByTestId("message-view");
    await expect(view.getByRole("region", { name: "Conversation (4 messages)" })).toBeVisible();
    await expect(view.getByRole("heading", { name: "2 attachments" })).toBeVisible();

    await page.getByTestId("help-button").click();
    await expect(page.getByRole("dialog", { name: "Search operators" })).toBeVisible();
  });
});
