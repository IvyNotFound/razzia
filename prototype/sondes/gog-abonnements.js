// Abonnements GOG : clé stable (titre de la case) et état, plus la façon d'enregistrer. Lecture seule.
for (let i = 0; i < 20 && !document.querySelector('input[type=checkbox]'); i++) await new Promise(r => setTimeout(r, 500));
await new Promise(r => setTimeout(r, 1500));
const clean = e => e?.textContent.replace(/\s+/g, ' ').trim() ?? '';
const rows = [...document.querySelectorAll('input[type=checkbox]')].map(c => {
  let box = c; for (let i = 0; i < 6 && box.parentElement && !clean(box); i++) box = box.parentElement;
  return { cle: c.name + '|' + clean(box).slice(0, 48), actif: c.checked, model: c.getAttribute('ng-model') || c.getAttribute('ng-checked') || null, change: c.getAttribute('ng-change') || c.getAttribute('ng-click') || null };
});
return {
  abonnements: rows,
  boutons: [...document.querySelectorAll('main button, .content button, form button, .btn, [type=submit]')].map(b => clean(b).slice(0, 40)).filter(Boolean).slice(0, 12),
  formulaires: [...document.forms].map(f => new URL(f.action).pathname).slice(0, 5),
};
