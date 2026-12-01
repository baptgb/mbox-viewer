import { describe, expect, it } from "vitest";
import { linkify } from "./linkify";

describe("linkify", () => {
  it("détecte URLs, www. et adresses email", () => {
    const parts = linkify("Voir https://docs.rust-lang.org/book/, www.example.org ou support@example.com.");
    expect(parts).toEqual([
      { kind: "text", text: "Voir " },
      { kind: "link", text: "https://docs.rust-lang.org/book/", href: "https://docs.rust-lang.org/book/" },
      { kind: "text", text: ", " },
      { kind: "link", text: "www.example.org", href: "https://www.example.org" },
      { kind: "text", text: " ou " },
      { kind: "link", text: "support@example.com", href: "mailto:support@example.com" },
      { kind: "text", text: "." },
    ]);
  });

  it("ne transforme pas les schémas dangereux", () => {
    expect(linkify("javascript:alert(1)")).toEqual([{ kind: "text", text: "javascript:alert(1)" }]);
  });
});
