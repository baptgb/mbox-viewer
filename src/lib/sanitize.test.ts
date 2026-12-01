import { describe, expect, it } from "vitest";
import type { InlineImage } from "../api/types";
import { buildSrcDoc, sanitizeEmailHtml } from "./sanitize";

const PNG = "data:image/png;base64,iVBORw0KGgo=";
const inline: InlineImage[] = [{ content_id: "<logo@lumen>", mime_type: "image/png", data_url: PNG }];

describe("sanitizeEmailHtml", () => {
  it("retire scripts, iframes, formulaires et gestionnaires on*", () => {
    const { html } = sanitizeEmailHtml(
      `<p onclick="steal()">Bonjour</p><script>alert(1)</script><iframe src="https://x"></iframe>
       <object data="x"></object><form action="https://x"><input name="a"></form><img src="x" onerror="alert(1)">`,
      { inlineImages: [], allowRemote: false },
    );
    expect(html).toContain("Bonjour");
    expect(html).not.toMatch(/<script|<iframe|<object|<form|<input|onclick|onerror|alert/i);
  });

  it("remplace les images cid: par les data URL", () => {
    const { html } = sanitizeEmailHtml(`<img src="cid:logo@lumen" alt="logo"><img src="cid:inconnu">`, {
      inlineImages: inline,
      allowRemote: false,
    });
    expect(html).toContain(`src="${PNG}"`);
    expect(html).not.toContain("cid:");
  });

  it("bloque les images distantes par défaut puis les autorise", () => {
    const raw = `<img src="https://tracker.example.com/pixel.gif"><div style="background:url(http://x.com/a.png)">t</div>`;
    const blocked = sanitizeEmailHtml(raw, { inlineImages: [], allowRemote: false });
    expect(blocked.blockedRemote).toBe(2);
    expect(blocked.html).not.toContain("tracker.example.com");
    expect(blocked.html).not.toContain("x.com/a.png");

    const allowed = sanitizeEmailHtml(raw, { inlineImages: [], allowRemote: true });
    expect(allowed.blockedRemote).toBe(0);
    expect(allowed.html).toContain("https://tracker.example.com/pixel.gif");
  });

  it("conserve les styles de l'en-tête et ouvre les liens à l'extérieur", () => {
    const { html } = sanitizeEmailHtml(
      `<html><head><style>.a{color:red}</style><title>t</title></head><body><a href="https://ex.com">x</a><a href="javascript:alert(1)">y</a></body></html>`,
      { inlineImages: [], allowRemote: false },
    );
    expect(html).toContain(".a{color:red}");
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
    expect(html).not.toContain("javascript:");
  });
});

describe("buildSrcDoc", () => {
  it("pose une CSP qui interdit les scripts et, par défaut, les ressources distantes", () => {
    const doc = buildSrcDoc("<p>x</p>", { allowRemote: false });
    expect(doc).toContain("Content-Security-Policy");
    expect(doc).toContain("default-src 'none'");
    expect(doc).not.toContain("img-src data: https:");
    expect(buildSrcDoc("<p>x</p>", { allowRemote: true })).toContain("img-src data: https: http:");
  });
});

describe("sanitizeEmailHtml — CSS modifié après validation (mXSS)", () => {
  const payload = (where: "head" | "body") => {
    const style =
      "<style>p{}<@import a;/style><@import a;img src=x onerror=alert(1)><@import a;link rel=preconnect href=https://t.example>" +
      "<@import a;form><@import a;input name=password><@import a;iframe src=https://t.example><@import a;base href=https://t.example/></style>";
    return where === "head"
      ? `<html><head>${style}</head><body>b</body></html>`
      : `<html><head></head><body>${style}b</body></html>`;
  };

  for (const where of ["head", "body"] as const) {
    it(`un « </style> » fabriqué par le nettoyage CSS ne fait pas sortir du <style> (${where})`, () => {
      const { html } = sanitizeEmailHtml(payload(where), { inlineImages: [], allowRemote: false });
      expect(html).not.toMatch(/onerror|<link|<form|<input|<iframe|<base/i);
      const doc = new DOMParser().parseFromString(buildSrcDoc(html, { allowRemote: false }), "text/html");
      expect(doc.querySelector("img[onerror], link, form, input, iframe, base[href]")).toBeNull();
      expect(doc.body.textContent).toContain("b");
      // aucun <style> ne contient de « < » (seul le CSS de base subsiste éventuellement)
      for (const s of Array.from(doc.querySelectorAll("style"))) expect(s.textContent).not.toContain("<");
    });
  }

  it("neutralise tout « < » restant dans le texte d'un <style>", () => {
    const { html } = sanitizeEmailHtml(`<style>p::after{content:"a < b"}</style><p>t</p>`, { inlineImages: [], allowRemote: false });
    expect(html).toContain('content:"a \\3C  b"');
    expect(html).not.toMatch(/<style>[^<]*<[^/]/);
  });

  it("un style légitime avec @import et url() distante reste nettoyé normalement", () => {
    const r = sanitizeEmailHtml(
      `<html><head><style>@import url(https://f.example/a.css); p{background:url(https://x.example/a.png)}</style></head><body>t</body></html>`,
      { inlineImages: [], allowRemote: false },
    );
    expect(r.html).toContain("<style>");
    expect(r.html).toContain("p{background:none}");
    expect(r.html).not.toContain("example");
    expect(r.blockedRemote).toBe(2);
  });
});
