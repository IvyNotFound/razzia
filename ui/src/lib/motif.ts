/** Dessin de repli d'une jaquette : toujours le même pour une offre donnée. */
type Tone = 1 | 2 | 3;
export type Shape = { tone: Tone; d?: string; c?: readonly [x: number, y: number, r: number] };

export const MOTIF_VIEW = "0 0 100 125";

export function hash(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i++) h = Math.imul(h ^ text.charCodeAt(i), 0x01000193) >>> 0;
  return (h ^ (h >>> 15)) >>> 0;
}

const box = (x: number, y: number, w: number, h: number): string => `M${x} ${y}h${w}v${h}h${-w}z`;

export function motif(id: string): Shape[] {
  const seed = hash(id);
  const pick = (shift: number, size: number): number => (seed >>> shift) % size;
  const shift = pick(4, 24) - 12;
  switch (seed % 5) {
    case 0: // soleil sur l'eau
      return [
        { c: [50 + shift, 56, 25], tone: 3 },
        { d: box(0, 62, 100, 63), tone: 1 },
        ...[66, 72, 79, 87, 96].map((y, i): Shape => {
          const w = 46 - i * 7 + pick(i * 3, 8);
          return { d: box(50 + shift - w / 2, y, w, 2.4), tone: 2 };
        }),
      ];
    case 1: // ondes
      return [62, 50, 39, 29, 20, 12].map((r, i) => ({
        c: [28 + shift, 74, r],
        tone: ([1, 2, 1, 3, 1, 3] as const)[i] ?? 1,
      }));
    case 2: // reliefs
      return [
        { c: [68 + shift, 48, 9], tone: 3 },
        { d: `M0 84L${26 + shift} 50L${52 + shift} 80L${70 + shift} 62L100 88V125H0z`, tone: 2 },
        { d: `M0 98L${40 - shift} 72L${72 - shift} 96L100 80V125H0z`, tone: 1 },
      ];
    case 3: // tours
      return Array.from({ length: 7 }, (_, i) => {
        const top = 44 + pick(i * 3, 30);
        return { d: box(8 + i * 12.4, top, 9.6, 125 - top), tone: ([1, 2, 1, 3, 2, 1, 2] as const)[i] ?? 1 };
      });
    default: // faisceau
      return [
        { d: `M${20 + shift} 125L${62 + shift} 0H${84 + shift}L${42 + shift} 125z`, tone: 1 },
        { d: `M${48 + shift} 125L${90 + shift} 0H${98 + shift}L${56 + shift} 125z`, tone: 2 },
        { c: [40 + shift, 64, 15], tone: 3 },
      ];
  }
}
