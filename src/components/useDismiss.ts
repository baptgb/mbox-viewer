import { useEffect, useRef, type RefObject } from "react";

/**
 * Ferme un popover au clic extérieur, au redimensionnement ou à la perte de focus de la fenêtre,
 * et rend le focus à l'élément actif à l'ouverture (si personne ne l'a pris entre-temps).
 */
export function useDismiss(ref: RefObject<HTMLElement | null>, onClose: () => void) {
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;
  useEffect(() => {
    const previous = document.activeElement;
    const close = () => onCloseRef.current();
    const onDown = (e: MouseEvent) => {
      if (!(e.target instanceof Node) || !ref.current?.contains(e.target)) close();
    };
    document.addEventListener("mousedown", onDown, true);
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("mousedown", onDown, true);
      window.removeEventListener("resize", close);
      window.removeEventListener("blur", close);
      const active = document.activeElement;
      const lost = !active || active === document.body || ref.current?.contains(active);
      if (lost && previous instanceof HTMLElement && previous.isConnected) previous.focus({ preventScroll: true });
    };
  }, [ref]);
}
