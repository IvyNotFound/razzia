// Page produit Epic : identifiants d'offre et zone de prix. Aucun clic.
const btn = [...document.querySelectorAll('button')].find(b => /^(obtenir|get|dans la biblioth)/i.test(b.textContent.trim()));
let box = btn; for (let i = 0; i < 7 && box?.parentElement; i++) { box = box.parentElement; if (/€|gratuit/i.test(box.innerText)) break; }
const leaf = e => !e.children.length && e.textContent.trim();
const html = [...document.scripts].map(s => s.textContent).join('\n').replace(/\\"/g, '"');
const ids = [...html.matchAll(/"offerId":"([^"]+)"/g)].map(m => m[1]);
const near = [...html.matchAll(/"originalPrice":(\d+)/g)].slice(0, 5).map(m => m[1]);
return {
  zone: box?.innerText.split('\n').map(s => s.trim()).filter(Boolean).slice(0, 12),
  barre: [...(box?.querySelectorAll('*') ?? [])].filter(e => leaf(e) && getComputedStyle(e).textDecorationLine.includes('line-through')).map(e => e.textContent.trim()),
  offerIds: [...new Set(ids)].slice(0, 5),
  sandbox: [...new Set([...html.matchAll(/"(?:sandboxId|namespace)":"([^"]+)"/g)].map(m => m[1]))].slice(0, 5),
  originalPrices: [...new Set(near)],
};
