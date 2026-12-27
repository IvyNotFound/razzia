// GOG : le cadeau annoncé par l'API et le bouton affiché désignent-ils le même jeu ? Aucun clic.
const q = id => document.querySelector(`[selenium-id="${id}"]`);
for (let i = 0; i < 20 && !q('giveawayButton'); i++) { q('giveawaySection')?.scrollIntoView(); await new Promise(r => setTimeout(r, 500)); }
const api = 'https://sections.gog.com/v1/pages/2f', qs = '?countryCode=FR&locale=en-US&currencyCode=EUR';
const page = await (await fetch(api + qs)).json();
const ids = [...JSON.stringify(page).matchAll(/"sectionId":"([^"]+)","sectionType":"GIVEAWAY_SECTION"/g)].map(m => m[1]);
const sec = ids[0] ? (await (await fetch(`${api}/sections/${ids[0]}${qs}`)).json()).properties : null;
const owned = (await (await fetch('/user/data/games', { credentials: 'include' })).json()).owned || [];
const link = q('giveawayOverlayLink')?.pathname ?? '';
return {
  sections: ids.length, idApi: sec?.product.id, titreApi: sec?.product.title, fin: sec?.endDate, nonExpire: sec ? new Date(sec.endDate) > new Date() : null,
  memeSlug: !!sec && link.endsWith('/' + sec.product.slug), titreDansBandeau: !!sec && (q('giveawayHeader')?.textContent ?? '').includes(sec.product.title),
  bouton: q('giveawayButton')?.textContent.trim() ?? null, dejaPossede: !!sec && owned.map(String).includes(String(sec.product.id)),
  lienPaiementDansBandeau: !!q('giveawaySection')?.querySelector('a[href*="checkout"], a[href*="cart"], [selenium-id*="Cart"]'),
};
