/**
 * Dessine le décor du raton : `node scripts/decor.mjs` écrit un SVG par lieu et par plan dans `src/assets/decor`.
 * Repère 460 × 400. Les pattes du raton sont à y = 336 : sa place dans chaque lieu est dans `src/parts/Scene.vue`.
 */
import { mkdirSync, writeFileSync } from "node:fs";

let seed = 1;
const rnd = (a = 0, b = 1) => ((seed = (seed * 16807) % 2147483647), a + ((seed % 10000) / 10000) * (b - a));
const n = (v) => +v.toFixed(1);
const c = (x, y, r, f, o) => `<circle cx="${n(x)}" cy="${n(y)}" r="${n(r)}" fill="${f}"${o ? ` opacity="${o}"` : ""}/>`;
const e = (x, y, rx, ry, f, t = "") => `<ellipse cx="${n(x)}" cy="${n(y)}" rx="${n(rx)}" ry="${n(ry)}" fill="${f}" ${t}/>`;
const p = (d, f, x = "") => `<path d="${d}" fill="${f}" ${x}/>`;
const g = (t, s) => `<g transform="${t}">${s}</g>`;
const line = (d, s, w) => `<path d="${d}" fill="none" stroke="${s}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;

// Arbre en boule : trois tons qui glissent vers la lumière, en haut à gauche. Pied en (0,0), 200 de haut.
function tree(x, y, s, [dark, mid, light], trunk, kind = 0) {
  const crowns = [
    [[0, -128, 50], [-38, -100, 36], [38, -98, 38], [-2, -86, 42]],
    [[0, -150, 36], [-24, -118, 36], [26, -112, 38], [0, -84, 40], [-30, -86, 28], [32, -84, 26]],
    [[-4, -112, 56], [30, -92, 38], [-34, -88, 34]],
  ][kind];
  const layer = (dx, dy, k, f) => crowns.map(([a, b, r]) => c(a + dx, b + dy, r * k, f)).join("");
  const [a, b, r] = crowns[0];
  return g(`translate(${x} ${y}) scale(${s})`,
    p("M-9 4C-6-24-6-50-7-86h14C6-50 7-24 11 4z", trunk) + line("M1-62q10-8 18-22M-1-48q-9-6-15-17", trunk, 6) +
    layer(0, 0, 1, dark) + layer(-6, -7, 0.83, mid) +
    c(a - 13, b - 16, r * 0.5, light) + c(a - 34, b + 14, r * 0.27, light) + c(a + 14, b - 24, r * 0.2, light) +
    [[18, 12], [27, 27], [8, 34], [-14, 40], [32, 48]].map(([u, v], i) => e(a + u, b + v, 4.6, 2.2, light, `opacity=".7" transform="rotate(${i % 2 ? 38 : -34} ${a + u} ${b + v})"`)).join(""));
}
// Touffe : brins souples en éventail
function tuft(x, y, h, count, tones, spread = 1) {
  let s = "";
  for (let i = 0; i < count; i++) {
    const k = count === 1 ? 0 : (i / (count - 1)) * 2 - 1, hh = h * (1 - 0.38 * k * k) * rnd(0.82, 1.1), lean = k * h * 0.55 * spread + rnd(-3, 3), w = h * 0.12 + 1.6, bx = x + k * h * 0.26 * spread;
    s += p(`M${n(bx - w)} ${n(y + 4)}Q${n(bx - w * 0.6 + lean * 0.2)} ${n(y - hh * 0.6)} ${n(bx + lean)} ${n(y - hh)}Q${n(bx + w * 0.9 + lean * 0.4)} ${n(y - hh * 0.45)} ${n(bx + w)} ${n(y + 4)}z`, tones[i % tones.length]);
  }
  return s;
}
const CREAM = "#f6ead2", CORAL = "#ec6b52", BLUSH = "#f3a48c", HONEY = "#e8b765";
// Marguerite : pétales ronds, légèrement tournée
const daisy = (x, y, s, stem, petal = CREAM, heart = HONEY, h = 26) => g(`translate(${x} ${y}) scale(${s})`,
  line(`M0 2Q${h * 0.12} ${-h * 0.5} 0 ${-h}`, stem, 3) + p(`M1 ${-h * 0.3}q10-9 14-3q-5 8-14 6z`, stem) +
  [0, 60, 120].map((a) => e(0, -h, 10.5, 4.6, petal, `transform="rotate(${a + 12} 0 ${-h})"`)).join("") + c(0, -h, 4.2, heart));
// Tulipe
const tulip = (x, y, s, stem, f = CORAL, h = 26) => g(`translate(${x} ${y}) scale(${s})`,
  line(`M0 2Q-3 ${-h * 0.5} 0 ${-h}`, stem, 3) + p(`M-1 ${-h * 0.25}q-13-5-14-18q12 2 14 12zM0 ${-h * 0.1}q11-4 13-15q-10 1-13 9z`, stem) +
  p(`M0 ${-h + 2}c-10 0-11-11-9-19q5 1 6 5q1-6 3-8q3 2 4 8q1-4 5-5c2 8 1 19-9 19z`, f));
const mushroom = (x, y, s, cap = CORAL, dot = CREAM, foot = "#e9dcc2", rot = 0) => g(`translate(${x} ${y}) rotate(${rot}) scale(${s})`,
  p("M-6 3C-4-5-5-10-5-16H6C6-10 5-5 8 3Q1 7-6 3z", foot) + p("M2-16h4C6-10 5-5 8 3Q5 5 2 5z", "#cdbd9f") +
  p("M-20-15C-20-32-10-40 1-40S21-31 21-15Q1-8-20-15z", cap) + p("M9-38C16-35 21-27 21-15q-6 2-11 3C14-20 14-30 9-38z", "#000", 'opacity=".12"') +
  c(-9, -25, 4, dot) + c(3, -33, 3, dot) + c(8, -21, 3.6, dot) + c(-2, -17, 2.2, dot));
const fern = (x, y, s, f, rot = 0) => g(`translate(${x} ${y}) rotate(${rot}) scale(${s})`,
  line("M0 0Q2-30 16-56", f, 3) + [[-3, -8, 15], [0, -18, 15], [3, -28, 13], [7, -38, 10], [11, -47, 7]].map(([a, b, l]) => e(a + 2 - l * 0.6, b - 3, l * 0.7, 4, f, `transform="rotate(28 ${a} ${b})"`) + e(a + 4 + l * 0.6, b - 1, l * 0.7, 4, f, `transform="rotate(-38 ${a + 2} ${b})"`)).join(""));
const stone = (x, y, s, f, l) => g(`translate(${x} ${y}) scale(${s})`, p("M-20 4C-23-8-12-15-1-15S20-9 20 4z", f) + p("M-14-4C-12-11-5-12 0-12q-3 5-14 8z", l));
const shadow = (x, w = 105) => e(x, 336, w, 11, "#0f1f1a", 'opacity=".38"');
const fade = (id, a, b) => `<linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${a}"/><stop offset="1" stop-color="${b}"/></linearGradient>`;
const halo = (id, f, o) => `<radialGradient id="${id}">${[[0, 1], [0.3, 0.78], [0.55, 0.42], [0.78, 0.13], [1, 0]].map(([k, v]) => `<stop offset="${k}" stop-color="${f}" stop-opacity="${n(v * o * 100) / 100}"/>`).join("")}</radialGradient>`;

const DAY = { mid: ["#35614f", "#40745d", "#4f8a6d"], near: ["#3f7d62", "#50987a", "#6fb692"], grass: ["#4c9474", "#5da883", "#3d7c60"], front: ["#6dbb94", "#57a37f", "#458a69"] };

// ---------- C. Petites îles
const RIM = "M36 330C54 304 142 298 230 298S406 304 424 330C416 347 330 355 230 355S44 347 36 330z";
const isle = (T) => p("M46 336C58 358 88 355 102 369Q113 385 135 378Q150 399 179 389Q204 407 232 395Q262 405 285 387Q312 395 330 375Q356 377 368 361Q402 356 414 336z", "url(#terre)") +
  line("M150 377q4-6 2-12M214 388q-3-8 1-14M288 378q5-6 3-13M96 358q5-4 4-9", "#646b7e", 3) + stone(182, 378, 0.42, "#646b7e", "#7d8497") + stone(326, 368, 0.45, "#646b7e", "#7d8497") +
  p("M36 330q5 17 17 9q6 18 20 10q8 14 21 5q10 15 24 5q12 14 27 3q12 13 27 3q13 12 28 1q14 12 28 0q13 11 27-1q12 12 26-2q11 11 24-3q11 11 23-4q10 10 20-6q9 8 17-8q12 4 15-12C412 348 48 348 36 330z", T.grass[2]) +
  p(RIM, T.grass[0]) + p("M62 324C92 308 164 303 230 303S368 308 398 324C346 338 114 338 62 324z", T.grass[1]) + [50, 70, 92, 368, 390, 410].map((x) => tuft(x, 327, 13, 3, T.front)).join("");
const paws = (from, to, T) => { let out = ""; for (let x = from; x <= to; x += 33) out += tuft(x, 345 + (x % 5), 17 * rnd(0.8, 1.1), 5, T.front); return out; };
const earth = fade("terre", "#4b5162", "#2a3040");
const STEM = "#2f6b54";
function island() {
  seed = 5; const T = DAY;
  return { defs: earth, back: [
    tree(88, 320, 1, T.near, "#4a4f60", 0) + tree(382, 318, 0.74, T.mid, "#4a4f60", 1),
    isle(T) + shadow(232, 100),
  ], front: [paws(128, 330, T) + daisy(74, 346, 1, STEM) + daisy(97, 350, 0.72, STEM, BLUSH, CREAM, 20) + tulip(364, 350, 0.85, STEM) + mushroom(392, 344, 0.66)] };
}
// Boîte de jeu debout, de face
const box = (x, y, w, h, f, art, rot = 0) => g(`translate(${x} ${y}) rotate(${rot})`,
  `<rect x="0" y="${-h}" width="${w}" height="${h}" rx="3" fill="${f}"/><rect x="0" y="${-h}" width="${w * 0.16}" height="${h}" rx="2" fill="#000" opacity=".2"/><rect x="${w * 0.24}" y="${-h * 0.92}" width="${w * 0.68}" height="${h * 0.8}" rx="2" fill="${CREAM}" opacity=".18"/>` + art);
const pot = (x, y, s, plant) => g(`translate(${x} ${y}) scale(${s})`, plant + p("M-15-20h30l-4 21q-11 4-22 0z", "#c4604a") + `<rect x="-18" y="-26" width="36" height="8" rx="3" fill="#dd7a5f"/>` + p("M5-18h10l-4 19q-4 2-8 2z", "#000", 'opacity=".13"'));
// Historique : le terrier aux trésors
function burrow() {
  seed = 21; const T = DAY;
  const crown = (dy, k, f) => [[96, 102, 50], [156, 80, 54], [228, 71, 58], [300, 78, 54], [358, 100, 48]].map(([x, y, r]) => c(x - dy, y - dy, r * k, f)).join("");
  return { rooted: true, defs: earth + halo("warm", "#f3c877", 0.95), back: [
    p("M92 336C130 314 134 250 132 190C130 140 126 110 112 84h232C330 112 326 150 326 190C326 260 332 314 372 336z", "#4a4152") + p("M122 334C150 304 152 240 152 180C152 130 146 104 134 84h150C268 116 264 150 264 190c0 76 8 124 30 144z", "#5d5162") +
      line("M172 110c8 30 10 54 8 84M330 306c-12-22-14-46-12-70", "#75677a", 4) + crown(0, 1, T.near[0]) + crown(6, 0.82, T.near[1]) + [[84, 86, 17], [140, 62, 19], [214, 51, 19], [288, 60, 17]].map(([x, y, r]) => c(x, y, r, T.near[2])).join(""),
    isle(T),
    p("M236 334V256a66 68 0 0 1 132 0v78z", "#806f80") + p("M246 334V258a56 58 0 0 1 112 0v76z", "#2a1f22") + p("M246 334V258a56 58 0 0 1 112 0v76z", "url(#warm)") + shadow(212, 92),
  ], front: [
    paws(150, 270, T) + box(318, 340, 34, 46, "#5b4e9b", c(20, -26, 7, CREAM), -4) + box(346, 350, 36, 48, "#c4503f", c(21, -27, 8, HONEY), 7) + box(384, 344, 30, 40, HONEY, c(17, -22, 7, "#c4503f"), 14) +
      g("translate(58 350)", `<rect x="0" y="-12" width="52" height="12" rx="3" fill="#c4503f"/><rect x="4" y="-23" width="44" height="11" rx="3" fill="#2f6f8f"/><rect x="1" y="-34" width="48" height="11" rx="3" fill="#5b4e9b"/><path d="M8-12v12M11-23v11M8-34v11" stroke="${CREAM}" stroke-width="3" opacity=".5"/>`) + daisy(126, 350, 0.75, STEM, CREAM, HONEY, 20),
  ] };
}
// Comptes : l'entrée de la cabane
function cabin() {
  seed = 31; const T = DAY;
  const planks = [70, 92, 114, 136, 158].map((x) => `M${x} 196V336`).join("");
  return { defs: earth + halo("warm", "#f3c877", 0.9), back: [
    tree(352, 318, 0.95, T.mid, "#4a4f60", 1),
    isle(T),
    g("translate(26 58) scale(.83)",
      p("M160 108v-50h26v66z", "#5d6578") + `<rect x="155" y="52" width="36" height="11" rx="5" fill="#737c91"/>` +
      p("M6 334C6 250 24 118 118 106C222 112 246 250 250 334z", "#6b6071") + p("M-6 252C0 148 50 82 122 82C202 82 252 148 262 252q-11 17-24 3q-12 15-25 1q-12 14-25 0q-12 14-25 0q-13 14-26 0q-12 14-25 0q-13 14-26 0q-12 14-25 0q-13 13-25 0q-10 12-22-4z", T.near[0]) +
      p("M20 206C30 142 70 102 122 98C92 120 66 156 60 206q-18 12-40 0z", T.near[1]) + daisy(196, 124, 0.7, T.near[2], CREAM, HONEY, 16) + daisy(84, 106, 0.66, T.near[2], BLUSH, CREAM, 16) + tuft(136, 86, 16, 3, T.front) +
      g("translate(4 0)", c(114, 262, 79, "#3f3646") + c(114, 262, 68, "#2f7d62") + `<clipPath id="porte"><circle cx="114" cy="262" r="68"/></clipPath><g clip-path="url(#porte)">${line(planks, "#246350", 3)}</g>` +
        c(114, 232, 19, "#3f3646") + c(114, 232, 14, "#f6d58c") + line("M114 218v28M100 232h28", "#3f3646", 3.5) + c(72, 272, 5.5, HONEY)) + p("M44 335q90-12 176 0v14q-90 8-160 0z", T.grass[1])) +
      // Lanterne
      line("M36 336V236q0-14 14-14", "#3f3646", 5) + c(52, 250, 40, "url(#warm)") + line("M50 222v10", "#3f3646", 3) + p("M42 238h20l4 24H38z", "#f6d58c") + p("M39 239q13-16 26 0zM36 262h32v6h-32z", "#3f3646") + shadow(296, 92),
  ], front: [
    paws(232, 360, T) + stone(110, 346, 0.9, "#646b7e", "#8088a0") + stone(140, 353, 0.7, "#646b7e", "#8088a0") + tulip(62, 348, 0.85, STEM) + daisy(80, 352, 0.7, STEM, CREAM, HONEY, 20) + mushroom(400, 343, 0.62),
  ] };
}
// Réglages : l'atelier sur une souche
function workshop() {
  seed = 41; const T = DAY;
  return { defs: earth + halo("warm", "#f3c877", 0.8), back: [
    tree(96, 316, 1.08, T.mid, "#4a4f60", 0) + tree(368, 318, 0.96, T.near, "#4a4f60", 1),
    line("M112 128Q190 196 300 92", "#4f5768", 3) + [0.2, 0.45, 0.7].map((k) => { const x = (1 - k) ** 2 * 112 + 2 * k * (1 - k) * 190 + k * k * 300, y = (1 - k) ** 2 * 128 + 2 * k * (1 - k) * 196 + k * k * 92; return c(x, y + 9, 20, "url(#warm)") + e(x, y + 9, 6, 8, "#f6d58c"); }).join(""),
    isle(T),
    p("M44 340C58 330 58 296 56 262h118c-2 34 0 66 16 78q-74 14-146 0z", "#6b5a62") + p("M128 262h46c-2 34 0 66 16 78q-22 5-42 6c-15-22-19-52-20-84z", "#54464f") + line("M76 288v32M97 292v38M116 286v24", "#85727a", 4) + e(115, 262, 61, 15, "#d3b38b") + e(115, 262, 44, 10, "none", 'stroke="#b3926c" stroke-width="3"') + e(115, 262, 25, 5, "none", 'stroke="#b3926c" stroke-width="3"') +
      pot(78, 260, 0.95, daisy(-6, -22, 0.9, STEM, CREAM, HONEY, 28) + tulip(7, -22, 0.8, STEM, CORAL, 20)) +
      g("translate(100 268) rotate(-12)", `<rect x="0" y="-5" width="54" height="8" rx="4" fill="#8c5a45"/><path d="M42-14h16q6 4 4 13t-4 12h-16z" fill="#8a93a6"/><path d="M42-14h6v25h-6z" fill="#b4bccb"/>`) +
      g("translate(124 250) rotate(-62)", `<rect x="0" y="-2" width="32" height="4" rx="1" fill="#b4bccb"/><rect x="-20" y="-6" width="22" height="12" rx="6" fill="${CORAL}"/>`) + shadow(294, 92),
  ], front: [
    paws(232, 356, T) + pot(66, 352, 0.85, tulip(-4, -22, 0.95, STEM, BLUSH, 22) + tulip(9, -22, 0.8, STEM, CORAL, 16)) + pot(102, 356, 0.62, fern(-2, -22, 0.6, T.near[1], -14) + fern(2, -22, 0.55, T.near[1], 12)) + daisy(388, 350, 0.75, STEM, CREAM, HONEY, 20) + mushroom(406, 342, 0.55),
  ] };
}
// Tutoriel : le sentier, d'île en île
function path() {
  seed = 51; const T = DAY;
  const islet = (x, y, s, on) => g(`translate(${x} ${y}) scale(${s})`, on + p("M-52 4Q-38 26-20 24Q-4 40 14 26Q38 26 52 4z", "#3a4152") + p("M-56 2C-46-12 46-12 56 2C48 14-48 14-56 2z", T.grass[2]) + p("M-54 0C-44-12 44-12 54 0C44 9-44 9-54 0z", T.grass[1]) + p("M-14 7C-10 0-6-4 2-9h14C12-3 14 2 18 6z", "#d8c9a3"));
  return { defs: earth, back: [
    islet(118, 122, 0.55, tree(-20, 0, 0.36, T.near, "#4a4f60", 0) + tree(24, -1, 0.28, T.mid, "#4a4f60", 1)) + islet(66, 200, 0.82, tree(-26, 0, 0.46, T.near, "#4a4f60", 1) + daisy(34, 2, 0.6, STEM, CREAM, HONEY, 16)) + tree(388, 318, 0.86, T.mid, "#4a4f60", 0),
    isle(T) + p("M96 306C84 314 110 322 104 332C98 342 92 346 104 354q24 2 48 1C136 348 142 340 146 332C150 320 130 312 136 303z", "#d8c9a3") + shadow(294, 92),
  ], front: [
    paws(232, 356, T) + `<rect x="60" y="262" width="9" height="84" rx="3" fill="#75606a"/>` + p("M30 264h60l16 13l-16 13H30q-4-13 0-26z", "#d3b38b") + line("M44 277h32m-9-8l9 8l-9 8", "#54464f", 4) + tuft(64, 348, 14, 3, T.front) + daisy(84, 350, 0.7, STEM, BLUSH, CREAM, 20) + mushroom(394, 344, 0.66) + daisy(372, 351, 0.7, STEM, CREAM, HONEY, 20),
  ] };
}

// Fiche d'un jeu : un vieil écran posé sur une souche
function screen() {
  seed = 61; const T = DAY;
  return { defs: earth + halo("lueur", "#a8d8ea", 0.6), back: [
    tree(84, 316, 1.02, T.near, "#4a4f60", 1) + tree(372, 318, 0.94, T.mid, "#4a4f60", 0),
    isle(T),
    p("M50 342C62 334 64 316 62 300h104c-2 18 0 34 14 42q-66 12-130 0z", "#6b5a62") + p("M126 300h40c-2 18 0 34 14 42q-20 4-38 5c-11-13-15-28-16-47z", "#54464f") + e(114, 300, 53, 11, "#d3b38b") + e(114, 300, 36, 7, "none", 'stroke="#b3926c" stroke-width="3"') +
      e(112, 240, 96, 78, "url(#lueur)") + line("M112 192l-20-26M112 192l22-30", "#5d6375", 3.5) + c(92, 166, 4, HONEY) + c(134, 162, 4, HONEY) +
      `<rect x="50" y="190" width="126" height="98" rx="16" fill="#cdbd9f"/><rect x="50" y="190" width="120" height="94" rx="15" fill="${CREAM}"/><clipPath id="ecran"><rect x="61" y="201" width="80" height="70" rx="9"/></clipPath><g clip-path="url(#ecran)"><rect x="61" y="201" width="80" height="70" fill="#2a2f57"/>${c(103, 236, 17, HONEY)}${p("M56 262q22-26 40-8q16-20 50 2v20H56z", "#2f7d62")}${p("M56 270q30-14 90-2v10H56z", "#50987a")}${p("M66 206h26q-20 16-22 40h-8z", "#fff", 'opacity=".13"')}</g>` +
      c(155, 216, 6.5, CORAL) + c(155, 236, 5, "#5d6375") + line("M150 252h10M150 259h10M150 266h10", "#b8a888", 2.6) + shadow(294, 92),
  ], front: [
    paws(232, 356, T) +
      // Manette et son fil
      line("M116 288q26 26 4 40t-18 14", "#3f4658", 3.5) + g("translate(92 346) rotate(-8)", p("M-24-9q24-7 48 0q9 20 0 22q-8 1-13-8h-22q-5 9-13 8q-9-2 0-22z", "#3f4658") + line("M-14-5v8M-18-1h8", CREAM, 2.8) + c(11, -4, 2.4, CORAL) + c(17, 0, 2.4, HONEY)) +
      daisy(56, 347, 0.75, STEM, CREAM, HONEY, 20) + mushroom(396, 344, 0.62) + tulip(376, 350, 0.75, STEM, BLUSH),
  ] };
}

// Trois plans : le lointain bouge peu, le sol porte le raton et ne bouge pas, le devant passe devant ses pattes.
const out = new URL("../src/assets/decor/", import.meta.url);
mkdirSync(out, { recursive: true });
for (const [name, draw] of Object.entries({ ile: island, terrier: burrow, cabane: cabin, atelier: workshop, sentier: path, lecture: screen })) {
  const { defs, back, front, rooted } = draw();
  const land = rooted ? 0 : back.findIndex((layer) => layer.includes(RIM));
  for (const [plane, layers] of [["loin", back.slice(0, land)], ["sol", back.slice(land)], ["devant", front]]) {
    if (layers.length === 0) continue;
    const body = layers.join("");
    const used = [...defs.matchAll(/<(\w+) id="(\w+)".*?<\/\1>/g)].filter(([, , id]) => body.includes(`#${id})`)).map(([def]) => def);
    writeFileSync(new URL(`${name}-${plane}.svg`, out), `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 8 460 400">${used.length ? `<defs>${used.join("")}</defs>` : ""}${body}</svg>\n`);
  }
}
