// AJOUT RÉEL sur Epic, un seul clic, seulement si toutes les preuves concordent.
// Captcha, acceptation ou réponse inconnue : on s'arrête et l'utilisateur termine lui-même.
const CLIC = true;
const TITRE = 'The Seven Enchantments', OFFRE = '1-432a422aed9c40b687d07679771eb7ca-bda730ac634349aca51c1e4f74a26d28';
const wait = ms => new Promise(r => setTimeout(r, ms));
const txt = e => e.textContent.replace(/\s+/g, ' ').trim();
const finals = () => [...document.querySelectorAll('button')].filter(b => txt(b) === 'Ajouter à la bibliothèque');
for (let i = 0; i < 14 && finals().length !== 1; i++) await wait(500);
await wait(1000);
const lignes = () => document.body.innerText.split('\n').map(s => s.trim()).filter(Boolean);
const montants = lignes().filter(l => /[€$£]/.test(l) && /\d/.test(l));
const captcha = () => [...document.querySelectorAll('iframe[src*="hcaptcha"], iframe[src*="recaptcha"], iframe[src*="challenges.cloudflare"]')].some(f => {
  const r = f.getBoundingClientRect();
  return r.width > 60 && r.height > 60 && r.bottom > 0 && f.checkVisibility({ opacityProperty: true, visibilityProperty: true });
});
const preuves = {
  bonneOffre: location.pathname === '/purchase' && new URLSearchParams(location.search).get('offers') === OFFRE,
  bonTitre: lignes().some(l => l === TITRE),
  totalZero: montants.length > 0 && montants.every(m => /^0,00\s*€$/.test(m)),
  boutonUnique: finals().length === 1 && !finals()[0].disabled,
  pasDeCaptcha: !captcha(),
  aucuneCase: document.querySelectorAll('input[type=checkbox]').length === 0,
};
if (!CLIC || Object.values(preuves).some(v => v !== true)) return { clic: false, preuves, nbMontants: montants.length };
finals()[0].click();
const succes = () => lignes().some(l => /merci|thank you|ajouté à votre bibliothèque|added to your library|commande .*(confirm|termin)/i.test(l));
const etat = () => ({ captcha: captcha(), succes: succes(), boutons: [...document.querySelectorAll('button')].filter(b => b.checkVisibility()).map(b => txt(b).slice(0, 40)).filter(Boolean).slice(0, 8) });
for (let i = 0; i < 14 && !captcha() && !succes(); i++) await wait(500);
const fin = etat();
return { clic: true, preuves, ...fin, aFinir: !fin.succes };
