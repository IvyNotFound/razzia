// Après l'ajout : possession par deux voies, sans cache. Lecture seule, seul Memoria est décrit.
const id = '1207659803', opt = { credentials: 'include', cache: 'no-store' };
const g = await fetch('/user/data/games?t=' + Date.now(), opt);
const cached = await fetch('/user/data/games', { credentials: 'include' });
const owned = (await g.json()).owned || [], ownedCache = (await cached.json()).owned || [];
const f = await fetch('/account/getFilteredProducts?mediaType=1&page=1&search=memoria', opt);
const lib = f.ok ? (await f.json()).products || [] : [];
const m = lib.find(p => p.title === 'Memoria');
const r = await fetch('/account/settings/orders/data?canceled=0&completed=1&in_progress=1&not_redeemed=1&page=1&pending=1&redeemed=1', opt);
const o = ((await r.json()).orders || []).find(o => JSON.stringify(o.products ?? '').includes('"Memoria"'));
return {
  sansCache: { nombre: owned.length, possede: owned.map(String).includes(id) },
  avecCache: { nombre: ownedCache.length, possede: ownedCache.map(String).includes(id), politique: cached.headers.get('cache-control') },
  bibliotheque: { status: f.status, trouve: !!m, memeId: m ? String(m.id) === id : null },
  commande: { isZero: o?.total?.isZero ?? null, statut: o?.status ?? null, champsProduit: Object.keys(o?.products?.[0] ?? {}), idProduit: String(o?.products?.[0]?.id ?? '') === id },
};
