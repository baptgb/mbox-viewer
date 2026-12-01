import { describe, expect, it } from "vitest";
import { externalUrl, linkify } from "./linkify";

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

describe("externalUrl", () => {
  it("n'accepte que http, https et mailto", () => {
    expect(externalUrl("https://example.com/x?a=1")).toBe("https://example.com/x?a=1");
    expect(externalUrl("HTTP://Example.com")).toBe("http://example.com/");
    expect(externalUrl("mailto:a@b.c")).toBe("mailto:a@b.c");
    expect(externalUrl("javascript:alert(1)")).toBeNull();
    expect(externalUrl("file:///etc/passwd")).toBeNull();
    expect(externalUrl("about:srcdoc#ancre")).toBeNull();
    expect(externalUrl("tauri://localhost/x")).toBeNull();
    expect(externalUrl("relative/path")).toBeNull();
    expect(externalUrl("")).toBeNull();
    expect(externalUrl(null)).toBeNull();
  });
});
