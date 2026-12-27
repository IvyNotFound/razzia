// AJOUT RÉEL sur GOG, un seul clic, seulement si toutes les preuves concordent.
const ATTENDU = '1207659803'; // Memoria, choisi explicitement par l'auteur
const q = id => document.querySelector(`[selenium-id="${id}"]`);
const txt = e => e?.textContent.replace(/\s+/g, ' ').trim() ?? '';
const wait = ms => new Promise(r => setTimeout(r, ms));
for (let i = 0; i < 16 && !q('giveawayButton') && !q('giveawayHeaderSuccess'); i++) { q('giveawaySection')?.scrollIntoView({ block: 'center' }); await wait(500); }
const api = 'https://sections.gog.com/v1/pages/2f', qs = '?countryCode=FR&locale=en-US&currencyCode=EUR';
const page = await (await fetch(api + qs)).json();
const ids = [...JSON.stringify(page).matchAll(/"sectionId":"([^"]+)","sectionType":"GIVEAWAY_SECTION"/g)].map(m => m[1]);
const sec = ids.length === 1 ? (await (await fetch(`${api}/sections/${ids[0]}${qs}`)).json()).properties : null;
const owned = (await (await fetch('/user/data/games', { credentials: 'include' })).json()).owned;
const btns = document.querySelectorAll('[selenium-id="giveawayButton"]');
const preuves = {
  unSeulCadeau: ids.length === 1,
  bonProduit: String(sec?.product.id) === ATTENDU && sec?.product.title === 'Memoria',
  nonExpire: !!sec && new Date(sec.endDate) > new Date(),
  memeSlug: !!sec && (q('giveawayOverlayLink')?.pathname ?? '').endsWith('/' + sec.product.slug),
  titreDansBandeau: txt(q('giveawayHeader')).startsWith('Giveaway: Claim Memoria '),
  boutonUnique: btns.length === 1 && txt(btns[0]) === 'Add to library',
  aucunPaiement: !!q('giveawaySection') && !q('giveawaySection').querySelector('a[href*="checkout"], a[href*="cart"], [selenium-id*="Cart"]'),
  pasPossede: Array.isArray(owned) && !owned.map(String).includes(ATTENDU),
};
if (Object.values(preuves).some(v => v !== true)) return { clic: false, preuves };
btns[0].click();
for (let i = 0; i < 24 && !q('giveawayHeaderSuccess') && !q('giveawayClaimingError'); i++) await wait(500);
return { clic: true, preuves, succesAffiche: !!q('giveawayHeaderSuccess'), erreurAffichee: !!q('giveawayClaimingError'), message: txt(q('giveawayHeaderSuccess')).slice(0, 100) };
