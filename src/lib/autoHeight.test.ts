import { describe, expect, it } from "vitest";
import { createHeightTracker } from "./autoHeight";

/**
 * Simule la boucle réelle : mesure au chargement, puis chaque redimensionnement de l'iframe
 * déclenche le ResizeObserver du body (si sa taille change) et donc une nouvelle mesure.
 */
function settle(contentFor: (frameHeight: number) => number, initial = 240, max = 60_000) {
  const tracker = createHeightTracker(initial, max);
  let updates = 0;
  let next = tracker.next(contentFor(tracker.height), false);
  while (next !== null && updates < 1000) {
    updates++;
    next = tracker.next(contentFor(tracker.height), true);
  }
  return { height: tracker.height, updates };
}

describe("createHeightTracker", () => {
  it("adopte la hauteur du contenu (plus grande ou plus petite)", () => {
    expect(settle(() => 900)).toEqual({ height: 900, updates: 1 });
    expect(settle(() => 120)).toEqual({ height: 120, updates: 1 });
    expect(settle(() => 240)).toEqual({ height: 240, updates: 0 });
  });

  it("converge quand la hauteur du contenu suit celle du viewport (100vh, height:100%)", () => {
    // min-height:100vh + padding 16 px haut et bas : contenu = viewport + 32, sans fin
    const vh = settle((h) => h + 32);
    expect(vh.updates).toBeLessThanOrEqual(2);
    expect(vh.height).toBeLessThan(400);
    // html,body{height:100%} : contenu = viewport
    expect(settle((h) => h).updates).toBe(0);
    // contenu plus haut que le viewport puis body à 100 % : stable
    expect(settle((h) => Math.max(h, 1500))).toEqual({ height: 1500, updates: 1 });
  });

  it("borne la hauteur au maximum", () => {
    expect(settle(() => 1e9, 240, 60_000).height).toBe(60_000);
  });

  it("suit les agrandissements successifs du contenu (images de même taille qui se chargent)", () => {
    const tracker = createHeightTracker(240, 60_000);
    expect(tracker.next(500, false)).toBe(500);
    expect(tracker.next(500, true)).toBeNull(); // le redimensionnement n'a rien changé
    expect(tracker.next(700, false)).toBe(700); // image de 200 px (événement load)
    expect(tracker.next(900, false)).toBe(900); // autre image de 200 px
    expect(tracker.next(900, true)).toBeNull(); // ResizeObserver (body agrandi par l'image)
    expect(tracker.next(1100, true)).toBe(1100); // contenu agrandi sans redimensionnement préalable
  });

  it("reset() oublie l'historique (nouveau chargement de l'iframe)", () => {
    const tracker = createHeightTracker(240, 60_000);
    expect(tracker.next(272, false)).toBe(272);
    tracker.reset();
    expect(tracker.next(304, true)).toBe(304);
  });
});
