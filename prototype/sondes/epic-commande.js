// Page de commande Epic : total, bouton final, cases et état du captcha. Aucun clic.
// Les lignes liées à un moyen de paiement sont écartées avant lecture.
const btn = () => [...document.querySelectorAll('button')].find(b => /^(ajouter à la bibliothèque|add to library|passer la commande|place order)$/i.test(b.textContent.trim()));
for (let i = 0; i < 20 && !btn(); i++) await new Promise(r => setTimeout(r, 500));
await new Promise(r => setTimeout(r, 1500));
const pay = /wallet|solde|carte|card|paypal|visa|mastercard|paiement|payment|@/i;
const lines = document.body.innerText.split('\n').map(s => s.trim()).filter(l => l && !pay.test(l));
const prix = [];
lines.forEach((l, i) => { if (/€|total|gratuit|remise|prix/i.test(l)) prix.push(l.slice(0, 70)); });
const vis = e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 40 && r.height > 40 && r.top > -500 && s.visibility !== 'hidden' && s.opacity !== '0'; };
const b = btn();
return {
  bouton: b?.textContent.trim() ?? null, actif: b ? !b.disabled : null, prix: prix.slice(0, 12),
  cases: [...document.querySelectorAll('input[type=checkbox]')].map(c => ({ coche: c.checked, libelle: (c.closest('label') ?? c.parentElement)?.textContent.trim().slice(0, 110) })),
  captchaVisible: [...document.querySelectorAll('iframe[src*="hcaptcha"], iframe[src*="recaptcha"]')].some(vis),
  mentions: lines.filter(l => /rétract|rembours|en cliquant|marketing|e-mail/i.test(l)).map(l => l.slice(0, 160)).slice(0, 4),
};
