// Identifiants publics de l'offre, lus dans les données de rendu autour du bouton. Aucun clic.
const btn = [...document.querySelectorAll('button')].find(b => /^(obtenir|get)$/i.test(b.textContent.trim()));
const key = btn && Object.keys(btn).find(k => k.startsWith('__reactFiber'));
const found = new Map(); const names = new Set();
const look = (o, d) => {
  if (!o || typeof o !== 'object' || d > 4 || o instanceof Node) return;
  for (const k of Object.keys(o).slice(0, 60)) {
    let v; try { v = o[k]; } catch { continue; }
    if (/offer|sandbox|namespace/i.test(k)) names.add(k);
    if (/^(offerId|sandboxId|namespace|catalogOfferId|offerNamespace)$/i.test(k) && typeof v === 'string' && v.length < 64) (found.get(k) ?? found.set(k, new Set()).get(k)).add(v);
    else if (typeof v === 'object') look(v, d + 1);
  }
};
let f = key ? btn[key] : null, n = 0;
while (f && n++ < 60) { look(f.memoizedProps, 0); f = f.return; }
return { bouton: !!btn, fibre: !!key, niveaux: n, ids: Object.fromEntries([...found].map(([k, v]) => [k, [...v].slice(0, 4)])), noms: [...names].slice(0, 20), scripts: document.scripts.length };
