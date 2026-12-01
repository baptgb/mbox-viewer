// Initialisation commune des tests vitest (environnement jsdom).
import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

afterEach(() => {
  cleanup();
  try {
    window.localStorage.clear();
  } catch {
    // stockage indisponible : rien à nettoyer
  }
});

// jsdom ne calcule aucune mise en page : la liste virtualisée a besoin d'une hauteur non nulle
// pour rendre des lignes. On simule une fenêtre de 1000×800.
for (const [prop, value] of [
  ["offsetHeight", 800],
  ["offsetWidth", 1000],
  ["clientHeight", 800],
  ["clientWidth", 1000],
] as const) {
  Object.defineProperty(HTMLElement.prototype, prop, { configurable: true, get: () => value });
}

// jsdom n'implémente pas scrollTo / scrollIntoView.
if (!Element.prototype.scrollTo) {
  Element.prototype.scrollTo = function scrollTo() {};
}
if (!Element.prototype.scrollIntoView) {
  Element.prototype.scrollIntoView = function scrollIntoView() {};
}
