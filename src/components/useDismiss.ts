import { useEffect, useRef, useState, type RefObject } from "react";

/**
 * Ferme un popover au clic extérieur, à la molette hors de lui, au redimensionnement ou à la perte
 * de focus de la fenêtre, et rend le focus à l'élément actif à l'ouverture (si personne ne l'a pris
 * entre-temps).
 */
export function useDismiss(ref: RefObject<HTMLElement | null>, onClose: () => void) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  // capturé au premier rendu, avant qu'un `autoFocus` du popover ne prenne le focus
  const [previous] = useState(() => document.activeElement);
  useEffect(() => {
    const close = () => onCloseRef.current();
    const onDown = (e: Event) => {
      if (!(e.target instanceof Node) || !ref.current?.contains(e.target)) close();
    };
    document.addEventListener("mousedown", onDown, true);
    // défilement à la molette hors du popover (le sien est ignoré) : il ne suit pas la liste
    document.addEventListener("wheel", onDown, { capture: true, passive: true });
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("mousedown", onDown, true);
      document.removeEventListener("wheel", onDown, { capture: true });
      window.removeEventListener("resize", close);
      window.removeEventListener("blur", close);
      const active = document.activeElement;
      const lost = !active || active === document.body || ref.current?.contains(active);
      if (lost && previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
    };
  }, [ref, previous]);
}
