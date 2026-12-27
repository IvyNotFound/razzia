// Décoche uniquement les abonnements que l'ajout a activés : partenaires, promotions.
const cibles = ['5353f0f4-3c06-11ee-b0fc-fa163ec9fc5f', '6c689b94-18f1-11ea-9c45-00163e4e09cc'];
const wait = ms => new Promise(r => setTimeout(r, ms));
const box = id => [...document.querySelectorAll('input[type=checkbox]')].filter(c => (c.getAttribute('ng-change') || c.getAttribute('ng-click') || '').includes(`changeSubscriptionChannel('${id}')`));
for (let i = 0; i < 12 && !box(cibles[0]).length; i++) await wait(500);
await wait(1000);
const out = [];
for (const id of cibles) {
  const b = box(id);
  if (b.length !== 1) { out.push({ id, resultat: 'case introuvable' }); continue; }
  const avant = b[0].checked;
  if (avant) { b[0].click(); await wait(2500); }
  out.push({ id, avant, apres: box(id)[0]?.checked });
}
return out;
