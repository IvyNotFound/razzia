import { execFile } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { promisify } from "node:util";
import { inflateSync } from "node:zlib";
import { afterAll, beforeAll, describe, expect, test, vi } from "vitest";
import { createApp } from "vue";
import { setLanguage } from "../src/i18n";
import TitleBar from "../src/parts/TitleBar.vue";

/**
 * Contrôle de pixels des boutons de fenêtre, dessinés par Edge sans fenêtre à chaque échelle de Windows.
 * Un trait posé au bord d'un SVG disparaît à 125 % : seule la vraie mise à l'échelle le montre.
 */
let maximized = false;
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ isMaximized: async () => maximized }) }));

const EDGE = ["ProgramFiles(x86)", "ProgramFiles"].map((name) => join(process.env[name] ?? "", "Microsoft/Edge/Application/msedge.exe")).find(existsSync);
const SCALES = [1, 1.25, 1.5, 1.75, 2, 2.25, 2.5, 3];
const BAR = 34;
const BUTTON = 46;
const folder = mkdtempSync(join(tmpdir(), "razzia-barre-"));
afterAll(() => rmSync(folder, { recursive: true, force: true, maxRetries: 5 }));

async function markup(state: boolean): Promise<string> {
  maximized = state;
  const host = document.createElement("div");
  const app = createApp(TitleBar);
  app.mount(host);
  await new Promise((done) => setTimeout(done));
  const html = host.innerHTML;
  app.unmount();
  return html;
}

/** PNG de Chromium : 8 bits, RVB ou RVBA, sans entrelacement. */
function decode(png: Buffer): { width: number; height: number; light: (x: number, y: number) => number } {
  const width = png.readUInt32BE(16);
  const height = png.readUInt32BE(20);
  const size = png[25] === 6 ? 4 : 3;
  const parts: Buffer[] = [];
  for (let at = 8; at < png.length; at += png.readUInt32BE(at) + 12)
    if (png.toString("latin1", at + 4, at + 8) === "IDAT") parts.push(png.subarray(at + 8, at + 8 + png.readUInt32BE(at)));
  const raw = inflateSync(Buffer.concat(parts));
  const row = width * size;
  const out = new Uint8Array(row * height);
  for (let y = 0; y < height; y++)
    for (let i = 0; i < row; i++) {
      const left = i < size ? 0 : out[y * row + i - size]!;
      const up = y === 0 ? 0 : out[(y - 1) * row + i]!;
      const corner = y === 0 || i < size ? 0 : out[(y - 1) * row + i - size]!;
      const near = [left, up, corner].map((v) => Math.abs(left + up - corner - v));
      const paeth = near[0]! <= near[1]! && near[0]! <= near[2]! ? left : near[1]! <= near[2]! ? up : corner;
      const guess = [0, left, up, (left + up) >> 1, paeth][raw[y * (row + 1)]!]!;
      out[y * row + i] = raw[y * (row + 1) + 1 + i]! + guess;
    }
  return { width, height, light: (x, y) => out[y * row + x * size]! };
}

describe.skipIf(!EDGE && !process.env.CI)("boutons de fenêtre", () => {
  let head = "";
  let bars: string[] = [];
  // Toutes les façons de tomber entre deux pixels : au quart de pixel physique, puis largeurs paires et impaires.
  const widths = (scale: number) => [...Array.from({ length: 8 }, (_, i) => 300 + i / 4 / scale), 301, 302, 303, 301.4];

  beforeAll(async () => {
    await setLanguage("fr");
    const css = /<style scoped>(.*)<\/style>/s.exec(readFileSync("src/parts/TitleBar.vue", "utf8"))![1]!;
    bars = [await markup(false), await markup(true)].map((html) => html.replace(/<img[^>]*>/g, "").replace("asleep", ""));
    // Les styles communs comptent aussi : taille des boîtes, couleur des boutons.
    head = `<!doctype html><style>${readFileSync("src/base.css", "utf8")}${css}html{background:#1f4d3e}</style>`;
  });

  test.concurrent.each(SCALES)("tous les traits sont là à l'échelle %d", { timeout: 40_000 }, async (scale) => {
    const rows = bars.flatMap((bar) => widths(scale).map((width) => ({ bar, width })));
    const file = join(folder, `${scale}.html`);
    const shot = join(folder, `${scale}.png`);
    writeFileSync(file, head + rows.map(({ bar, width }) => `<div style="width:${width}px">${bar}</div>`).join(""));
    await promisify(execFile)(EDGE ?? "msedge", [
      "--headless", "--hide-scrollbars", "--no-first-run",
      // Le défaut ne vient qu'avec le rendu graphique, simulé pour être le même sur toutes les machines.
      "--enable-gpu-rasterization", "--ignore-gpu-blocklist", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
      `--user-data-dir=${join(folder, `profil-${scale}`)}`,
      `--force-device-scale-factor=${scale}`, `--window-size=500,${rows.length * BAR + 200}`, `--screenshot=${shot}`, pathToFileURL(file).href,
    ]);
    if (process.env.GARDER) writeFileSync(join(process.env.GARDER, `${scale}.png`), readFileSync(shot));
    const image = decode(readFileSync(shot));

    /** Nombre de traits croisés en partant d'un point du bouton, en pixels CSS depuis son centre. */
    const crossed = (row: number, button: number, from: [number, number], step: [number, number], length: number): number => {
      const x = (rows[row]!.width - BUTTON * (2.5 - button) + from[0]) * scale;
      const y = (row * BAR + BAR / 2 + from[1]) * scale;
      let count = 0;
      let inside = false;
      for (let i = 0; i <= length * scale; i++) {
        const lit = image.light(Math.floor(x + step[0] * i), Math.floor(y + step[1] * i)) > 0x1f + 90;
        if (lit && !inside) count++;
        inside = lit;
      }
      return count;
    };
    const around = (row: number, button: number, from: [number, number]) => ({
      haut: crossed(row, button, from, [0, -1], 9),
      droite: crossed(row, button, from, [1, 0], 9),
      bas: crossed(row, button, from, [0, 1], 9),
      gauche: crossed(row, button, from, [-1, 0], 9),
    });
    rows.forEach(({ width }, row) => {
      const where = `largeur ${width}`;
      const restore = row >= rows.length / 2;
      expect(crossed(row, 0, [0, -8], [0, 1], 16), `réduire, ${where}`).toBe(1);
      expect(crossed(row, 0, [-3.5, -8], [0, 1], 16) + crossed(row, 0, [3.5, -8], [0, 1], 16), `réduire, bouts, ${where}`).toBe(2);
      // Restaurer : le carré de devant, puis celui de derrière qui dépasse en haut et à droite.
      if (restore) expect(around(row, 1, [-1, 1]), `restaurer, ${where}`).toEqual({ haut: 2, droite: 2, bas: 1, gauche: 1 });
      else expect(around(row, 1, [0, 0]), `agrandir, ${where}`).toEqual({ haut: 1, droite: 1, bas: 1, gauche: 1 });
      for (const y of [-3.5, 3.5]) expect(crossed(row, 2, [-8, y], [1, 0], 16), `fermer, ${y}, ${where}`).toBe(2);
    });
  });
});
