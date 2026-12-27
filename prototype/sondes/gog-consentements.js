// Réglages d'abonnement et de confidentialité GOG : libellés et états. Aucune modification.
for (let i = 0; i < 16 && !document.querySelector('input[type=checkbox], [role=switch]'); i++) await new Promise(r => setTimeout(r, 500));
const txt = e => e?.textContent.replace(/\s+/g, ' ').trim().slice(0, 90) || null;
return {
  path: location.pathname,
  cases: [...document.querySelectorAll('input[type=checkbox], [role=switch]')].slice(0, 30).map(c => {
    let box = c; for (let i = 0; i < 6 && box.parentElement && !txt(box); i++) box = box.parentElement;
    return { nom: c.name || c.id || null, valeur: (c.value || '').slice(0, 40), coche: c.checked ?? c.getAttribute('aria-checked'), libelle: txt(box) };
  }),
};
