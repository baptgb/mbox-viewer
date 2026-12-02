import { afterEach, describe, expect, it } from "vitest";
import { setLang } from "../i18n";
import { errorMessage, toAppError } from "./errors";

const other = (message: string) => ({ kind: "other", message });

describe("errorMessage: known contract messages are translated", () => {
  afterEach(() => setLang("en"));

  it("English: name validation, duplicates, not found, cap, mailbox not ready", () => {
    setLang("en");
    expect(errorMessage(other("The name cannot be empty"))).toBe("The name cannot be empty");
    expect(errorMessage(other("The name cannot exceed 60 characters"))).toBe("The name cannot exceed 60 characters");
    expect(errorMessage(other("The name cannot contain control characters"))).toBe("The name cannot contain control characters");
    expect(errorMessage(other("The name cannot contain quotation marks"))).toBe("The name cannot contain quotation marks");
    expect(errorMessage(other('A tag named "client atlas" already exists'))).toBe("A tag named “client atlas” already exists");
    expect(errorMessage(other('A folder named "Trips" already exists'))).toBe("A folder named “Trips” already exists");
    expect(errorMessage(other("Invalid color: 16 (expected 0 to 15)"))).toBe("Invalid color: 16 (expected 0 to 15)");
    expect(errorMessage(other("Tag not found: t_1"))).toBe("Tag not found: t_1");
    expect(errorMessage(other("Folder not found: f_2"))).toBe("Folder not found: f_2");
    expect(errorMessage(other("Too many results (612 345) for a folder (max 500 000)"))).toBe(
      "Too many results (612,345) for a folder (max 500,000)",
    );
    expect(errorMessage({ kind: "index", message: 'index: mailbox "Archive" is not ready (stale)' })).toBe(
      "The mailbox “Archive” is not ready: wait for indexing to finish or reindex it.",
    );
  });

  it("French: the same backend messages, translated", () => {
    setLang("fr");
    expect(errorMessage(other("The name cannot be empty"))).toBe("Le nom ne peut pas être vide");
    expect(errorMessage(other("The name cannot exceed 60 characters"))).toBe("Le nom ne doit pas dépasser 60 caractères");
    expect(errorMessage(other('A tag named "X" already exists'))).toBe("Un tag nommé « X » existe déjà");
    expect(errorMessage({ kind: "index", message: 'mailbox "Boîte" is not ready (indexing)' })).toBe(
      "La boîte mail « Boîte » n'est pas prête : attendez la fin de l'indexation ou réindexez-la.",
    );
  });

  it("unknown message rendered as is", () => {
    expect(errorMessage(new Error("boom"))).toBe("boom");
    expect(errorMessage(other("Unexpected error"))).toBe("Unexpected error");
    expect(toAppError(other("The name cannot be empty")).message).toBe("The name cannot be empty");
  });
});
