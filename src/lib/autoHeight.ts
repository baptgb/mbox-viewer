// Hauteur automatique de l'iframe du corps HTML.
//
// Le contenu d'un email peut dépendre de la hauteur du viewport de l'iframe (boilerplate de
// newsletter `html,body{height:100%}`, `min-height:100vh`) : agrandir l'iframe agrandit alors le
// contenu, qui relance la mesure… sans fin. On détecte ce couplage : si, juste après un
// redimensionnement que nous avons provoqué, le contenu a grandi exactement d'autant, on s'arrête.

export interface HeightTracker {
  /** Hauteur actuellement appliquée à l'iframe (px). */
  readonly height: number;
  /**
   * Nouvelle mesure de la hauteur du contenu. `fromObserver` : mesure déclenchée par le
   * ResizeObserver (donc possiblement par notre propre redimensionnement).
   * Retourne la hauteur à appliquer, ou `null` s'il n'y a rien à changer.
   */
  next(contentHeight: number, fromObserver: boolean): number | null;
  /** Oublie l'historique des mesures (nouveau document chargé dans l'iframe). */
  reset(): void;
}

export function createHeightTracker(initial: number, max: number): HeightTracker {
  let height = initial;
  let last: { frame: number; content: number } | null = null;
  let resizedByUs = false;

  return {
    get height() {
      return height;
    },
    next(contentHeight, fromObserver) {
      const content = Math.min(max, Math.max(0, Math.ceil(contentHeight)));
      const previous = last;
      last = { frame: height, content };
      const afterOwnResize = fromObserver && resizedByUs;
      if (fromObserver) resizedByUs = false;
      if (content <= 0 || content === height) return null;
      if (afterOwnResize && previous && content > height && height !== previous.frame) {
        const grownBy = content - previous.content;
        const resizedBy = height - previous.frame;
        // Le contenu suit le viewport : ne pas relancer la boucle.
        if (Math.abs(grownBy - resizedBy) <= 1) return null;
      }
      height = content;
      resizedByUs = true;
      return height;
    },
    reset() {
      last = null;
      resizedByUs = false;
    },
  };
}

/**
 * Marqueur de fin de contenu ajouté après le corps assaini (élément personnalisé : DOMPurify
 * retire ceux de l'email, et les styles inline `!important` résistent au CSS de l'email).
 * `clear:both` le place sous les flottants, que WebKit n'inclut pas dans `body.scrollHeight`.
 */
export const CONTENT_END_TAG = "mbv-end";
export const CONTENT_END_MARKUP = `<${CONTENT_END_TAG} aria-hidden="true" style="display:block!important;clear:both!important;height:0!important;margin:0!important;padding:0!important;border:0!important"></${CONTENT_END_TAG}>`;

function px(value: string | undefined): number {
  return value ? Number.parseFloat(value) || 0 : 0;
}

/**
 * Hauteur du contenu du document de l'iframe, sans dépendre du viewport autant que possible
 * (`documentElement.scrollHeight` vaut au moins la hauteur du viewport et empêcherait de réduire
 * l'iframe) : maximum entre le bas du body (débordements compris) et le marqueur de fin.
 */
export function measureContentHeight(doc: Document): number {
  const body = doc.body;
  if (!body) return doc.documentElement?.scrollHeight ?? 0;
  const view = doc.defaultView;
  const scrollY = view?.scrollY ?? 0;
  const style = view?.getComputedStyle(body);
  const marginBottom = px(style?.marginBottom);
  const fromBody = body.getBoundingClientRect().top + scrollY + body.scrollHeight + marginBottom;
  const end = body.querySelector(CONTENT_END_TAG);
  const fromEnd = end
    ? end.getBoundingClientRect().bottom + scrollY + px(style?.paddingBottom) + px(style?.borderBottomWidth) + marginBottom
    : 0;
  // +1 : arrondi de scrollHeight (évite une barre de défilement interne pour une fraction de pixel)
  return Math.max(fromBody, fromEnd) + 1;
}
