// Composants tiers livrés avec Razzia, et leurs licences, textes compris.
//   node licences.mjs <fichier de sortie>
// Rust : ce qui est vraiment lié dans l'exécutable, sans les outils de test ni de construction.
// npm : ce que l'interface embarque. Échoue si une licence manque ou n'est pas dans la liste.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
// Aucune n'oblige à publier Razzia sous une autre licence. MPL-2.0 ne porte que sur ses propres fichiers.
const ALLOWED = new Set(["MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "0BSD", "CC0-1.0", "Unlicense", "Unicode-3.0", "MPL-2.0"]);

/** Vrai si l'expression SPDX peut être satisfaite avec les licences permises. */
function allowed(expression) {
  const words = expression.replaceAll("/", " OR ").match(/[()]|[^\s()]+/g) ?? [];
  let at = 0;
  const one = () => {
    if (words[at] !== "(") return ALLOWED.has(words[at++]);
    at++;
    const inner = any();
    at++;
    return inner;
  };
  const chain = (word, next, join) => () => {
    let value = next();
    while (words[at] === word) {
      at++;
      value = join(next(), value);
    }
    return value;
  };
  const all = chain("AND", one, (a, b) => a && b);
  const any = chain("OR", all, (a, b) => a || b);
  return any() && at === words.length;
}

const texts = (folder) =>
  readdirSync(folder)
    .filter((name) => /^(licen[cs]e|copying|notice|unlicense)/i.test(name) && !/\.(rs|js|html)$/i.test(name))
    .sort()
    .flatMap((name) => {
      try {
        return [readFileSync(join(folder, name), "utf8").replaceAll("\r\n", "\n").trim()];
      } catch {
        return []; // dossier
      }
    });

function rust() {
  const args = ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"];
  const { packages, resolve } = JSON.parse(execFileSync("cargo", args, { cwd: root, maxBuffer: 1 << 28 }));
  const byId = new Map(packages.map((p) => [p.id, p]));
  const nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const visit = (id) => {
    if (seen.has(id)) return;
    seen.add(id);
    for (const { pkg, dep_kinds } of nodes.get(id).deps) if (dep_kinds.some((k) => k.kind === null)) visit(pkg);
  };
  visit(packages.find((p) => p.name === "razzia").id);
  return [...seen]
    .map((id) => byId.get(id))
    .filter((p) => p.source)
    .map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository ?? `https://crates.io/crates/${p.name}`, texts: texts(dirname(p.manifest_path)) }));
}

function npm() {
  const { packages } = JSON.parse(readFileSync(join(root, "ui/package-lock.json"), "utf8"));
  return Object.entries(packages)
    .filter(([path, p]) => path && !p.dev && !p.devOptional && !p.optional && existsSync(join(root, "ui", path)))
    .map(([path]) => {
      const folder = join(root, "ui", path);
      const p = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
      return { name: p.name, version: p.version, license: p.license, url: `https://www.npmjs.com/package/${p.name}`, texts: texts(folder) };
    });
}

// Livrés à l'intérieur d'un composant ci-dessous, ou avec l'installateur.
const EMBEDDED = [
  ["SQLite", "domaine public", "https://www.sqlite.org/copyright.html"],
  ["Microsoft Edge WebView2 Loader", "licence du SDK WebView2", "https://www.nuget.org/packages/Microsoft.Web.WebView2"],
  ["NSIS (installateur)", "zlib/libpng", "https://nsis.sourceforge.io/License"],
  ["nsis_tauri_utils (installateur)", "MIT OR Apache-2.0", "https://github.com/tauri-apps/nsis-tauri-utils"],
];

const sections = [["Rust", rust()], ["npm", npm()]];
const bad = sections.flatMap(([, list]) => list).filter((p) => !p.license || !allowed(p.license));
if (bad.length) {
  console.error(`licence absente ou non prévue : ${bad.map((p) => `${p.name} (${p.license})`).join(", ")}`);
  process.exit(1);
}

const out = ["Razzia: third-party components and their licences", "Razzia : composants tiers et leurs licences", ""];
const known = new Map(); // texte -> noms
for (const [title, list] of sections) {
  list.sort((a, b) => a.name.localeCompare(b.name, "en") || a.version.localeCompare(b.version, "en"));
  out.push(`== ${title} (${list.length})`, "");
  for (const p of list) {
    out.push(`${p.name} ${p.version} | ${p.license} | ${p.url}`);
    for (const text of p.texts) known.set(text, [...(known.get(text) ?? []), `${p.name} ${p.version}`]);
  }
  out.push("");
}
out.push(`== Embedded / Embarqués (${EMBEDDED.length})`, "", ...EMBEDDED.map((e) => e.join(" | ")), "");
for (const [text, names] of known) out.push("=".repeat(78), names.join(", "), "-".repeat(78), text, "");
writeFileSync(process.argv[2], out.join("\n"));
console.log(`ok : ${sections.map(([title, list]) => `${list.length} composants ${title}`).join(", ")}, ${known.size} textes de licence`);
