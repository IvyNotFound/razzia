// Remplit l'unique champ de clé, s'il est vide. Ne coche rien et ne valide rien.
if (location.origin !== ARGS.origin || location.pathname.replace(/\/$/, '') !== ARGS.path) return 'ailleurs';
const fields = [...document.querySelectorAll(ARGS.field)].filter(e => e instanceof HTMLInputElement && e.getClientRects().length > 0 && !e.disabled && !e.readOnly);
if (fields.length !== 1) return 'champ absent';
if (fields[0].value !== '') return fields[0].value === ARGS.code ? 'rempli' : 'champ occupé';
// Par le vrai mutateur : la page tient son propre état et ignorerait une simple affectation.
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(fields[0], ARGS.code);
fields[0].dispatchEvent(new Event('input', { bubbles: true }));
fields[0].dispatchEvent(new Event('change', { bubbles: true }));
return fields[0].value === ARGS.code ? 'rempli' : 'champ refusé';
