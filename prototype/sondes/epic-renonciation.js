// Textes publics de la renonciation au droit de rétractation d'Epic (clés eu.waiver.*). Aucun clic.
await new Promise(r => setTimeout(r, 2500));
const dec = s => s.replace(/\\u([0-9a-f]{4})/gi, (_, h) => String.fromCharCode(parseInt(h, 16)));
const out = {};
for (const s of document.scripts) if (!s.src) for (const m of dec(s.textContent).matchAll(/"((?:eu\.)?waiver[\w.\-]*|eu\.[\w.\-]+)":"((?:[^"\\]|\\.)*)"/gi)) out[m[1]] = m[2].slice(0, 1200);
return { langue: document.documentElement.lang, textes: out };
