// Dessine les icônes provisoires : `node scripts/icones.mjs`. Aucune dépendance.
// Remplaçables par simple copie : icons/icon.ico (application), icons/tray/{dark,light}-N.png
// (zone de notification) et icons/tray/{dark,light}-alert-N.png (action requise).
// Un aimant, calé sur la grille de pixels à chaque taille au lieu d'être réduit d'une grande image.
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const OUT = path.join(import.meta.dirname, "../src-tauri/icons");
const SAMPLES = 8;

const ACCENT = [98, 210, 168];
const CRAIE = [244, 241, 234];
const FOND = [30, 31, 33];

// [largeur, épaisseur des branches, haut, bas, longueur du pôle, fente]
const TRAY = {
  16: [12, 4, 1, 15, 3, 1],
  20: [16, 5, 1, 19, 4, 1],
  24: [18, 6, 2, 22, 5, 1],
  32: [24, 8, 2, 30, 6, 2],
  40: [30, 10, 3, 37, 8, 2],
  48: [36, 12, 3, 45, 9, 3],
};
const APP = {
  16: [10, 3, 3, 13, 3, 1],
  20: [12, 4, 4, 16, 3, 1],
  24: [14, 4, 4, 20, 4, 1],
  32: [18, 6, 6, 26, 5, 1],
  40: [22, 7, 8, 33, 6, 2],
  48: [26, 8, 9, 39, 7, 2],
  64: [36, 11, 12, 53, 10, 3],
  128: [70, 22, 25, 105, 19, 5],
  256: [140, 44, 50, 210, 38, 10],
};

/** 0 : hors de l'aimant, 1 : corps, 2 : pôle. */
function magnet(n, [w, t, top, bottom, pole, gap], x, y) {
  const r = w / 2;
  const dx = Math.abs(x - n / 2);
  const cy = bottom - r;
  if (y > cy) {
    const d = Math.hypot(dx, y - cy);
    return d <= r && d >= r - t ? 1 : 0;
  }
  if (y < top || dx > r || dx < r - t) return 0;
  if (y < top + pole) return 2;
  return y < top + pole + gap ? 0 : 1;
}

function roundedSquare(n, x, y) {
  const r = n * 0.22;
  const dx = Math.max(r - x, x - (n - r), 0);
  const dy = Math.max(r - y, y - (n - r), 0);
  return Math.hypot(dx, dy) <= r;
}

/** `colorAt(x, y)` rend une couleur ou `null`. Alpha non prémultiplié. */
function raster(n, colorAt) {
  const px = Buffer.alloc(n * n * 4);
  for (let j = 0; j < n; j++)
    for (let i = 0; i < n; i++) {
      const sum = [0, 0, 0];
      let hits = 0;
      for (let k = 0; k < SAMPLES * SAMPLES; k++) {
        const c = colorAt(i + ((k % SAMPLES) + 0.5) / SAMPLES, j + (Math.floor(k / SAMPLES) + 0.5) / SAMPLES);
        if (!c) continue;
        hits++;
        c.forEach((v, q) => (sum[q] += v));
      }
      if (hits) px.set([...sum.map((v) => Math.round(v / hits)), Math.round((255 * hits) / SAMPLES ** 2)], (j * n + i) * 4);
    }
  return px;
}

function tray(n, ink, badge) {
  const r = n * 0.25;
  const c = n - r;
  return raster(n, (x, y) => {
    const d = Math.hypot(x - c, y - c);
    if (badge && d <= r) return badge;
    if (badge && d <= r + n / 16) return null;
    return magnet(n, TRAY[n], x, y) ? ink : null;
  });
}

const app = (n) =>
  raster(n, (x, y) => {
    if (!roundedSquare(n, x, y)) return null;
    return [FOND, ACCENT, CRAIE][magnet(n, APP[n], x, y)];
  });

function png(n, px) {
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(zlib.crc32(body), body.length + 4);
    return out;
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(n, 0);
  head.writeUInt32BE(n, 4);
  head.set([8, 6], 8);
  const rows = Buffer.alloc((n * 4 + 1) * n);
  for (let y = 0; y < n; y++) px.copy(rows, y * (n * 4 + 1) + 1, y * n * 4, (y + 1) * n * 4);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", head),
    chunk("IDAT", zlib.deflateSync(rows, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

function ico(images) {
  const dir = Buffer.alloc(6 + images.length * 16);
  dir.writeUInt16LE(1, 2);
  dir.writeUInt16LE(images.length, 4);
  let offset = dir.length;
  images.forEach(([n, data], i) => {
    const e = 6 + i * 16;
    dir.set([n % 256, n % 256], e);
    dir.writeUInt16LE(1, e + 4);
    dir.writeUInt16LE(32, e + 6);
    dir.writeUInt32LE(data.length, e + 8);
    dir.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([dir, ...images.map(([, data]) => data)]);
}

fs.mkdirSync(path.join(OUT, "tray"), { recursive: true });
// Nom du thème : celui de la barre des tâches, pas la couleur de l'encre.
for (const [theme, ink, badge] of [
  ["dark", [255, 255, 255], [255, 176, 46]],
  ["light", [27, 27, 27], [201, 74, 0]],
])
  for (const n of Object.keys(TRAY).map(Number)) {
    fs.writeFileSync(path.join(OUT, "tray", `${theme}-${n}.png`), png(n, tray(n, ink)));
    fs.writeFileSync(path.join(OUT, "tray", `${theme}-alert-${n}.png`), png(n, tray(n, ink, badge)));
  }
fs.writeFileSync(path.join(OUT, "icon.ico"), ico(Object.keys(APP).map(Number).map((n) => [n, png(n, app(n))])));

// Planche de contrôle, hors du dépôt : `node scripts/icones.mjs planche.png`
if (process.argv[2]) {
  const zoom = 6;
  const cells = [
    ...Object.keys(TRAY).map(Number).flatMap((n) => [[n, tray(n, [255, 255, 255]), [32, 32, 32]], [n, tray(n, [255, 255, 255], [255, 176, 46]), [32, 32, 32]], [n, tray(n, [27, 27, 27]), [238, 238, 238]], [n, tray(n, [27, 27, 27], [201, 74, 0]), [238, 238, 238]]]),
    ...[16, 20, 24, 32, 40, 48].flatMap((n) => [[n, app(n), [32, 32, 32]], [n, app(n), [238, 238, 238]]]),
  ];
  const cell = 52 * zoom;
  const cols = 6;
  const size = cell * cols;
  const px = Buffer.alloc(size * size * 4, 255);
  cells.forEach(([n, src, bg], i) => {
    const ox = (i % cols) * cell;
    const oy = Math.floor(i / cols) * cell;
    for (let y = 0; y < cell; y++)
      for (let x = 0; x < cell; x++) {
        const s = (Math.floor(y / zoom) * n + Math.floor(x / zoom)) * 4;
        const inside = x < n * zoom && y < n * zoom;
        const a = inside ? src[s + 3] / 255 : 0;
        px.set([0, 1, 2].map((q) => Math.round((inside ? src[s + q] : 0) * a + bg[q] * (1 - a))), ((oy + y) * size + ox + x) * 4);
      }
  });
  fs.writeFileSync(process.argv[2], png(size, px));
}
