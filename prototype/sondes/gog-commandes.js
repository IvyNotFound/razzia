// Historique GOG : uniquement des agrégats, jamais les titres ni les montants payés.
const r = await fetch('/account/settings/orders/data?canceled=0&completed=1&in_progress=1&not_redeemed=1&page=1&pending=1&redeemed=1', { credentials: 'include' });
if (!r.ok) return { status: r.status };
const j = await r.json(), o = j.orders || [];
return { status: r.status, pages: j.totalPages, lues: o.length, champs: Object.keys(o[0] || {}), champsTotal: Object.keys(o[0]?.total || {}),
  totalZero: o.filter(x => x.total && Number(x.total.amount) === 0).length, isFree: o.filter(x => x.total?.is_free === true).length };
