import { afterEach, describe, expect, it } from "vitest";
import { setLang } from "../i18n";
import { errorMessage, toAppError } from "./errors";

const other = (message: string) => ({ kind: "other", message });

describe("errorMessage : messages connus du contrat traduits", () => {
  afterEach(() => setLang("fr"));

  it("anglais : validations de nom, doublons, introuvables, plafond, mailbox non prête", () => {
    setLang("en");
    expect(errorMessage(other("Le nom ne peut pas être vide"))).toBe("The name cannot be empty");
    expect(errorMessage(other("Le nom ne doit pas dépasser 60 caractères"))).toBe("The name cannot be longer than 60 characters");
    expect(errorMessage(other("Le nom ne peut pas contenir de caractère de contrôle"))).toBe("The name cannot contain control characters");
    expect(errorMessage(other("Le nom ne peut pas contenir de guillemets"))).toBe("The name cannot contain quotation marks");
    expect(errorMessage(other("Un tag nommé « client atlas » existe déjà"))).toBe("A tag named “client atlas” already exists");
    expect(errorMessage(other("Un dossier nommé « Voyages » existe déjà"))).toBe("A folder named “Voyages” already exists");
    expect(errorMessage(other("Couleur invalide : 16 (attendu : 0 à 15)"))).toBe("Invalid color: 16 (expected 0 to 15)");
    expect(errorMessage(other("Tag introuvable : t_1"))).toBe("Tag not found: t_1");
    expect(errorMessage(other("Dossier introuvable : f_2"))).toBe("Folder not found: f_2");
    expect(errorMessage(other("Trop de résultats (612 345) pour un dossier (max 500 000)"))).toBe(
      "Too many results (612,345) for a folder (max 500,000)",
    );
    expect(errorMessage({ kind: "index", message: "index: la mailbox « Boîte » n'est pas prête (stale)" })).toBe(
      "The mailbox “Boîte” is not ready: wait for indexing to finish or reindex it.",
    );
  });

  it("français : même texte que le contrat ; message inconnu rendu tel quel", () => {
    expect(errorMessage(other("Un tag nommé « X » existe déjà"))).toBe("Un tag nommé « X » existe déjà");
    expect(errorMessage(new Error("boom"))).toBe("boom");
    setLang("en");
    expect(errorMessage(other("Erreur inattendue"))).toBe("Erreur inattendue");
    expect(toAppError(other("Le nom ne peut pas être vide")).message).toBe("Le nom ne peut pas être vide");
  });
});
