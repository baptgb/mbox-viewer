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

test.describe("Annotations : tags et dossiers", () => {
  function sidebarTag(page: Page, name: string) {
    return page.locator(`[data-testid="sidebar-tag"][data-name="${name}"]`);
  }
  function sidebarFolder(page: Page, name: string) {
    return page.locator(`[data-testid="sidebar-folder"][data-name="${name}"]`);
  }

  test("créer un tag, l'appliquer par clic droit, le retrouver via la barre latérale et via tag:", async ({ page }) => {
    await gotoApp(page);
    await expect(page.getByTestId("sidebar-tags")).toBeVisible();

    await page.getByTestId("new-tag").click();
    await page.getByTestId("tag-name-input").fill("Relecture");
    await page.getByTestId("tag-form").getByTestId("color-teal").click();
    await page.getByTestId("tag-name-input").press("Enter");
    await expect(sidebarTag(page, "Relecture")).toContainText("0");

    const subject = (await rows(page).nth(2).locator(".row-subject").innerText()).trim();
    await rows(page).nth(2).click({ button: "right" });
    const menu = page.getByTestId("context-menu");
    await menu.getByRole("menuitem", { name: "Tags" }).click();
    await menu.getByRole("menuitemcheckbox", { name: "Relecture" }).click();
    await expect(menu.getByRole("menuitemcheckbox", { name: "Relecture" })).toHaveAttribute("aria-checked", "true");
    // Échap ferme d'abord le sous-menu, puis le menu (comme un menu natif)
    await page.keyboard.press("Escape");
    await expect(menu.getByRole("menuitemcheckbox", { name: "Relecture" })).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(rows(page).nth(2).getByTestId("row-tags")).toHaveAttribute("title", /Relecture/);
    await expect(sidebarTag(page, "Relecture")).toContainText("1");

    await sidebarTag(page, "Relecture").click();
    await expect(page.getByTestId("search-input")).toHaveValue('tag:"Relecture"');
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
    await expect(rows(page).first().locator(".row-subject")).toHaveText(subject);

    await search(page, "tag:relecture");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
    await search(page, "-tag:relecture");
    await expect(page.getByTestId("result-count")).toHaveText(`${TOTAL - 1} résultats`);
  });

  test("créer un dossier depuis une recherche, puis y glisser un message", async ({ page }) => {
    await gotoApp(page);
    await search(page, "label:Factures");
    await expect(page.getByTestId("result-count")).toHaveText("5 résultats");

    await page.getByTestId("save-to-folder").click();
    await page.getByRole("menuitem", { name: "Nouveau dossier…" }).click();
    const dialog = page.getByTestId("name-dialog");
    // requête d'un seul terme : son libellé est proposé comme nom
    await expect(dialog.getByTestId("name-input")).toHaveValue("Factures");
    await expect(dialog).toContainText("Les 5 résultats");
    await dialog.getByTestId("name-input").fill("Comptabilité");
    await dialog.getByTestId("name-submit").click();
    await expect(dialog).toHaveCount(0);
    await expect(sidebarFolder(page, "Comptabilité")).toContainText("5");

    // glisser-déposer (pointer events) d'un message hors du dossier
    await search(page, "from:léa annecy has:attachment");
    await expect(page.getByTestId("result-count")).toHaveText("1 résultat");
    const row = rows(page).first();
    const from = await row.boundingBox();
    const to = await sidebarFolder(page, "Comptabilité").boundingBox();
    if (!from || !to) throw new Error("positions attendues");
    await page.mouse.move(from.x + 80, from.y + 20);
    await page.mouse.down();
    await page.mouse.move(from.x + 60, from.y + 30, { steps: 3 });
    await page.mouse.move(to.x + 40, to.y + to.height / 2, { steps: 8 });
    await expect(page.getByTestId("drag-ghost")).toHaveText("1 message");
    await expect(sidebarFolder(page, "Comptabilité").locator("xpath=..")).toHaveClass(/is-drop-target/);
    await page.mouse.up();
    await expect(page.getByTestId("drag-ghost")).toHaveCount(0);
    await expect(page.getByTestId("toast").filter({ hasText: "1 message ajouté à « Comptabilité »" })).toBeVisible();
    await expect(sidebarFolder(page, "Comptabilité")).toContainText("6");

    await sidebarFolder(page, "Comptabilité").click();
    await expect(page.getByTestId("search-input")).toHaveValue('folder:"Comptabilité"');
    await expect(page.getByTestId("result-count")).toHaveText("6 résultats");
  });

  test("renommer un dossier et supprimer un tag (avec confirmation)", async ({ page }) => {
    await gotoApp(page);
    await sidebarFolder(page, "Voyages").click();
    await expect(page.getByTestId("result-count")).toHaveText("4 résultats");

    await sidebarFolder(page, "Voyages").click({ button: "right" });
    await page.getByTestId("context-menu").getByRole("menuitem", { name: "Renommer" }).click();
    const input = page.getByTestId("folder-name-input");
    await expect(input).toHaveValue("Voyages");
    await input.fill("Vacances");
    await input.press("Enter");
    await expect(sidebarFolder(page, "Vacances")).toBeVisible();
    await expect(sidebarFolder(page, "Voyages")).toHaveCount(0);
    await expect(page.getByTestId("search-input")).toHaveValue('folder:"Vacances"');
    await expect(page.getByTestId("result-count")).toHaveText("4 résultats");

    await sidebarTag(page, "Client Atlas").click({ button: "right" });
    await page.getByTestId("context-menu").getByRole("menuitem", { name: "Supprimer…" }).click();
    const confirm = page.getByTestId("confirm-dialog");
    await expect(confirm).toContainText("Supprimer le tag « Client Atlas » ?");
    await confirm.getByRole("button", { name: "Annuler" }).click();
    await expect(sidebarTag(page, "Client Atlas")).toBeVisible();

    await sidebarTag(page, "Client Atlas").click({ button: "right" });
    await page.getByTestId("context-menu").getByRole("menuitem", { name: "Supprimer…" }).click();
    await confirm.getByTestId("confirm-delete").click();
    await expect(sidebarTag(page, "Client Atlas")).toHaveCount(0);
    await expect(page.getByTestId("toast").filter({ hasText: "Tag « Client Atlas » supprimé" })).toBeVisible();
  });

  test("sélection multiple, menu contextuel au clavier ; Échap ferme le menu sans fermer le message", async ({ page }) => {
    await gotoApp(page);
    await rows(page).nth(0).click();
    await expect(page.getByTestId("message-view")).toBeVisible();
    await rows(page).nth(3).click({ modifiers: ["Shift"] });
    await expect(page.getByTestId("selection-count")).toHaveText("4 sélectionnés");

    await rows(page).nth(1).click({ button: "right" });
    const menu = page.getByRole("menu", { name: "Actions pour 4 messages" });
    await expect(menu).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("menuitem", { name: "Nouveau tag…" })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("menuitem", { name: "Nouveau tag…" })).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("context-menu")).toHaveCount(0);
    await expect(page.getByTestId("message-view")).toBeVisible();
    await expect(page.getByTestId("selection-count")).toHaveText("4 sélectionnés");

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("selection-count")).toHaveCount(0);
    await expect(page.getByTestId("message-view")).toBeVisible();
  });

  test("vue d'un tag : nom de dossier proposé accepté, retrait du tag au clavier (Maj+F10)", async ({ page }) => {
    await gotoApp(page);
    await sidebarTag(page, "À traiter").click();
    await expect(page.getByTestId("search-input")).toHaveValue('tag:"À traiter"');
    const count = await rows(page).count();
    expect(count).toBeGreaterThan(1);
    await expect(page.getByTestId("result-count")).toHaveText(`${count} résultats`);

    await page.getByTestId("save-to-folder").click();
    await page.getByRole("menuitem", { name: "Nouveau dossier…" }).click();
    const dialog = page.getByTestId("name-dialog");
    await expect(dialog.getByTestId("name-input")).toHaveValue("À traiter");
    await dialog.getByTestId("name-submit").click();
    await expect(dialog).toHaveCount(0);
    await expect(sidebarFolder(page, "À traiter")).toContainText(String(count));

    // clavier seul : sélection, menu contextuel de la ligne, retrait du tag
    const list = page.getByTestId("message-list");
    await list.focus();
    await page.keyboard.press("j");
    const first = await rows(page).first().getAttribute("data-id");
    await page.keyboard.press("Shift+F10");
    const menu = page.getByRole("menu", { name: "Actions pour 1 message" });
    await expect(menu).toBeVisible();
    await expect(menu).toBeFocused();
    await page.keyboard.press("ArrowDown"); // « Tags »
    await page.keyboard.press("ArrowRight");
    await expect(page.getByRole("menuitemcheckbox", { name: "À traiter" })).toBeFocused();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("context-menu")).toHaveCount(0);
    await expect(list).toBeFocused();
    // la ligne retirée quitte la vue, le compteur suit celui de la barre latérale
    await expect(page.getByTestId("result-count")).toHaveText(`${count - 1} résultats`);
    await expect(page.locator(`[data-testid="message-row"][data-id="${first}"]`)).toHaveCount(0);
    await expect(sidebarTag(page, "À traiter")).toContainText(String(count - 1));
  });

  test("dialogue « Nouveau tag » : Tab reste dans le dialogue, Échap le ferme", async ({ page }) => {
    await gotoApp(page);
    await rows(page).nth(1).click({ button: "right" });
    const menu = page.getByTestId("context-menu");
    await menu.getByRole("menuitem", { name: "Tags" }).click();
    await menu.getByRole("menuitem", { name: "Nouveau tag…" }).click();
    const dialog = page.getByTestId("name-dialog");
    await expect(dialog.getByTestId("name-input")).toBeFocused();
    await page.keyboard.type("X");
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Tab");
      expect(await page.evaluate(() => document.activeElement?.closest("[data-testid=name-dialog]") !== null)).toBe(true);
    }
    await page.keyboard.press("Shift+Tab");
    expect(await page.evaluate(() => document.activeElement?.closest("[data-testid=name-dialog]") !== null)).toBe(true);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
  });

  test("copier une adresse depuis le volet de lecture", async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    await gotoApp(page);
    await search(page, "from:léa annecy has:attachment");
    await rows(page).first().click();
    const from = page.getByTestId("field-from");
    await from.locator(".addr").first().hover();
    await from.getByRole("button", { name: "Copier l'adresse lea.dubois@gmail.com" }).click();
    await expect(page.getByTestId("toast").filter({ hasText: "Adresse copiée" })).toContainText("lea.dubois@gmail.com");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("lea.dubois@gmail.com");
  });
});
