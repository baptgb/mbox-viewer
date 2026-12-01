import type { Segment } from "../lib/highlight";

/** Rend des segments texte ; les correspondances deviennent <mark>. Jamais de HTML brut. */
export function Highlighted({ segments }: { segments: readonly Segment[] }) {
  return (
    <>
      {segments.map((s, i) => (s.hit ? <mark key={i}>{s.text}</mark> : <span key={i}>{s.text}</span>))}
    </>
  );
}

