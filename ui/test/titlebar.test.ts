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
 * Pixel check of the window buttons, drawn by headless Edge at each Windows scale.
 * A line at the edge of an SVG disappears at 125%: only real scaling shows it.
 */
let maximized = false;
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ isMaximized: async () => maximized }) }));

const EDGE = ["ProgramFiles(x86)", "ProgramFiles"].map((name) => join(process.env[name] ?? "", "Microsoft/Edge/Application/msedge.exe")).find(existsSync);
const SCALES = [1, 1.25, 1.5, 1.75, 2, 2.25, 2.5, 3];
const BAR = 34;
const BUTTON = 46;
const folder = mkdtempSync(join(tmpdir(), "razzia-bar-"));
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

/** PNG from Chromium: 8 bits, RGB or RGBA, not interlaced. */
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
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (row + 1)];
    for (let i = 0; i < row; i++) {
      const left = i < size ? 0 : out[y * row + i - size]!;
      const up = y === 0 ? 0 : out[(y - 1) * row + i]!;
      let guess = filter === 1 ? left : filter === 2 ? up : filter === 3 ? (left + up) >> 1 : 0;
      if (filter === 4) {
        const corner = y === 0 || i < size ? 0 : out[(y - 1) * row + i - size]!;
        const [a, b, c] = [Math.abs(up - corner), Math.abs(left - corner), Math.abs(left + up - 2 * corner)];
        guess = a <= b && a <= c ? left : b <= c ? up : corner;
      }
      out[y * row + i] = raw[y * (row + 1) + 1 + i]! + guess;
    }
  }
  return { width, height, light: (x, y) => out[y * row + x * size]! };
}

describe.skipIf(!EDGE && !process.env.CI)("window buttons", () => {
  let head = "";
  let bars: string[] = [];
  // Every way to fall between two pixels: by a quarter of a physical pixel, then even and odd widths.
  const widths = (scale: number) => [...Array.from({ length: 8 }, (_, i) => 300 + i / 4 / scale), 301, 302, 303, 301.4];

  beforeAll(async () => {
    await setLanguage("fr");
    const css = /<style scoped>(.*)<\/style>/s.exec(readFileSync("src/parts/TitleBar.vue", "utf8"))![1]!;
    bars = [await markup(false), await markup(true)].map((html) => html.replace(/<img[^>]*>/g, "").replace("asleep", ""));
    // The shared styles count too: box sizes, button colours.
    head = `<!doctype html><style>${readFileSync("src/base.css", "utf8")}${css}html{background:#1f4d3e}section{position:absolute;top:0}</style>`;
  });

  /** Draws every bar at each scale, then counts the lines. */
  async function verify(scales: number[], windows: number): Promise<void> {
    let left = 0;
    const blocks = scales.map((scale) => {
      const rows = bars.flatMap((bar) => widths(scale).map((width) => ({ bar, width })));
      const block = { scale, rows, left };
      left += Math.ceil(320 * scale);
      return block;
    });
    // Windows scaling zooms the whole page: `zoom` rounds the same way, several times per page.
    const html = blocks.map(({ scale, rows, left: x }) => {
      const zoom = scale / windows;
      return `<section style="zoom:${zoom};left:${x / scale}px">${rows.map(({ bar, width }) => `<div style="width:${width}px">${bar}</div>`).join("")}</section>`;
    });
    const name = `${windows}-${scales.length}`;
    const [file, shot] = [join(folder, `${name}.html`), join(folder, `${name}.png`)];
    writeFileSync(file, head + html.join(""));
    await promisify(execFile)(EDGE ?? "msedge", [
      "--headless", "--hide-scrollbars", "--no-first-run",
      // The defect only shows with GPU rasterization, emulated so that every machine gives the same result.
      "--enable-gpu-rasterization", "--ignore-gpu-blocklist", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
      `--user-data-dir=${join(folder, `profile-${name}`)}`, `--force-device-scale-factor=${windows}`,
      `--window-size=${Math.ceil(left / windows)},${Math.ceil((24 * BAR * Math.max(...scales)) / windows) + 200}`, `--screenshot=${shot}`, pathToFileURL(file).href,
    ]);
    if (process.env.KEEP) writeFileSync(join(process.env.KEEP, `${name}.png`), readFileSync(shot));
    const image = decode(readFileSync(shot));

    for (const { scale, rows, left: x0 } of blocks) {
      /** Number of lines crossed from a point of the button, in CSS pixels from its centre. */
      const crossed = (row: number, button: number, from: [number, number], step: [number, number], length: number): number => {
        const x = x0 + (rows[row]!.width - BUTTON * (2.5 - button) + from[0]) * scale;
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
        top: crossed(row, button, from, [0, -1], 9),
        right: crossed(row, button, from, [1, 0], 9),
        bottom: crossed(row, button, from, [0, 1], 9),
        left: crossed(row, button, from, [-1, 0], 9),
      });
      rows.forEach(({ width }, row) => {
        const where = `scale ${scale}, width ${width}`;
        const restore = row >= rows.length / 2;
        expect(crossed(row, 0, [0, -8], [0, 1], 16), `minimize, ${where}`).toBe(1);
        expect(crossed(row, 0, [-3.5, -8], [0, 1], 16) + crossed(row, 0, [3.5, -8], [0, 1], 16), `minimize, ends, ${where}`).toBe(2);
        // Restore: the front square, then the one behind that sticks out at the top right.
        if (restore) expect(around(row, 1, [-1, 1]), `restore, ${where}`).toEqual({ top: 2, right: 2, bottom: 1, left: 1 });
        else expect(around(row, 1, [0, 0]), `maximize, ${where}`).toEqual({ top: 1, right: 1, bottom: 1, left: 1 });
        for (const y of [-3.5, 3.5]) expect(crossed(row, 2, [-8, y], [1, 0], 16), `close, ${y}, ${where}`).toBe(2);
      });
    }
  }

  test("every line is there, from 100 to 300%", { timeout: 40_000 }, () => verify(SCALES, 1));
  // Safeguard: the real Windows option, where the old icon lost a side.
  test("and with the real 125% scale", { timeout: 40_000 }, () => verify([1.25], 1.25));
});
