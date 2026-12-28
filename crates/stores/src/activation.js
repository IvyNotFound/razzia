// Remplit l'unique champ de clé, s'il est vide. Ne coche rien et ne valide rien.
if (location.pathname.replace(/\/$/, '') !== ARGS.path) return 'ailleurs';
const fields = [...document.querySelectorAll(ARGS.field)].filter(e => e instanceof HTMLInputElement && shown(e, 0) && !e.disabled && !e.readOnly);
if (fields.length !== 1) return 'ailleurs';
if (fields[0].value !== '') return 'occupe';
// Par le vrai mutateur : la page tient son propre état et ignorerait une simple affectation.
Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(fields[0], ARGS.code);
for (const name of ['input', 'change']) fields[0].dispatchEvent(new Event(name, { bubbles: true }));
return fields[0].value === ARGS.code ? 'rempli' : 'refuse';
