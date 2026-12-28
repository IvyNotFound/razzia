// Généré depuis `src/epic.rs`, ne pas modifier : RAZZIA_RELEVE=1 cargo test -p razzia-stores releve
// Relevé de la page de commande Epic, en lecture seule. Aucun clic.
//
// Corps de fonction asynchrone, à exécuter sur store.epicgames.com/purchase. Rend chaque état
// différent de la page, avec son heure en millisecondes. Les textes sont masqués : lettres en x ou
// X, chiffres en 9 (0 reste 0), e-mails retirés. Ajouter le titre français du jeu s'il manque.
const TITLES = ['Bunnyhop', 'Together After Dark', 'Wondering Heart', 'Messager des morts', 'Pinlody Midnight Gold'];
const shown = (e, min) => {
    const r = e.getBoundingClientRect();
    return r.width > min && r.height > min && r.bottom > 0 && r.right > 0
        && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
};
const text = e => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
// `serde_json` trie les champs, pas la page : l'ordre ne doit pas compter.
const sorted = (_, v) => v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a < b ? -1 : 1)) : v;
const same = (a, b) => JSON.stringify(a, sorted) === JSON.stringify(b, sorted);
const mask = s => String(s ?? '').replace(/\s+/g, ' ').trim().slice(0, 80)
    .replace(/\S+@\S+/g, '@')
    .replace(/\p{L}/gu, c => c !== c.toLowerCase() ? 'X' : 'x')
    .replace(/[1-9]/g, '9')
    .replace(/[^\P{N}0-9]/gu, 'N')
    .replace(/[\p{Cf}\p{Co}\p{Cn}]/gu, c => '<U+' + c.codePointAt(0).toString(16) + '>')
    .replace(/@/g, '<e-mail>');
// Même calcul que `proof::fingerprint`.
const fnv = s => new TextEncoder().encode(s).reduce((h, b) => BigInt.asUintN(64, (h ^ BigInt(b)) * 0x100000001b3n), 0xcbf29ce484222325n).toString(16).padStart(16, '0');
const look = ARGS => {

const langs = [
    document.documentElement.lang,
    window.__reactRouterDataRouter?.state?.loaderData?.root?.locale,
    ...[...document.scripts].map(s => /"localizationData":\{"locale":"([^"]*)"/.exec(s.textContent)?.[1]),
].filter(Boolean).map(l => String(l).slice(0, 20));

const isCookie = e => !!e.closest('[id^="onetrust-"], [id*="cookie" i], [class*="cookie" i]');
const buttons = [...document.querySelectorAll('button')].filter(b => shown(b, 4));

const clean = s => s.replace(/\s+/g, ' ').trim();
const digit = /\p{N}/u;
const roots = [document];
for (const root of roots) for (const e of root.querySelectorAll('*')) if (e.shadowRoot) roots.push(e.shadowRoot);
const every = roots.flatMap(r => [...r.querySelectorAll('*')]).filter(e => !e.closest('head, script, style, template, noscript'));
const texts = [document.body, ...roots.slice(1).flatMap(r => [...r.children])].filter(e => !e.matches('script, style, template'));
const page = texts.map(e => e.innerText ?? e.textContent ?? '').join('\n');
const lines = page.split('\n').map(clean).filter(Boolean);
const title = clean(ARGS.title);

const private = /wallet|solde|carte|card|paypal|visa|mastercard|paiement|payment|prélev|débit|récompense|reward|@/i;
const amount = /^(?:[-\u2212]?\d[\d.,\u0020\u00a0\u202f]*(?:--)?\s?(?:\p{Sc}|[A-Z]{3})|(?:\p{Sc}|[A-Z]{3})\s?[-\u2212]?\d[\d.,\u0020\u00a0\u202f]*)$/u;
// En lettres, un mot entier seulement : « Europe » n'est pas une devise, « 12euros » en est une.
const money = /\p{Sc}|(?<!\p{L})(?:euros?|dollars?|centimes?|EUR|USD|GBP|CHF|CAD|AUD|NZD|PLN|SEK|NOK|DKK|CZK|HUF|RON|BGN|TRY|JPY|CNY|KRW|BRL|MXN|kr|zł|kč|ft|lei|лв)(?!\p{L})/iu;
const priced = new RegExp(`\\p{Sc}|\\p{N}\\s*(?:${money.source})|(?:${money.source})\\s*\\p{N}|\\d[.,]\\d`, 'iu');
// *Euro Truck Simulator 2* contient une devise, mais aucun montant.
const isTitle = s => s === title && !priced.test(s);
const wording = /^(?:sous|total|prix|montant|reste|pay|paiement|somme|solde|carte|livraison|abonnement|frais|taxe|tva|remise|achat|facture|commande|mensu|annu|price|amount|due|fee|tax|sub)/i;
const account = /^\p{L}{4,}[\p{L}\p{N}_-]*$/u;
const email = /^[a-z0-9][a-z0-9._+-]*@(?:[a-z0-9-]+\.)+[a-z]{2,}$/i;
const copyright = /^(?:copyright\s*)?©\s*(?:19|20)\d\d(?:\s*[-–]\s*(?:19|20)\d\d)?(?![\p{N}.]|,\p{N})\P{N}*$/iu;
// Une ligne faite de plusieurs éléments collés n'est pas un nom : `Sous-total` et `12` se
// lisent « Sous-total12 ». Chaque texte de la page est donc aussi relevé séparément, sans tenir
// compte de la casse : la ligne est lue telle que le style l'affiche.
const alone = new Set();
for (const root of roots) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) alone.add(clean(walk.currentNode.data).toLowerCase());
}
const near = (i, test) => [lines[i - 1], lines[i + 1]].some(l => l !== undefined && test(l));
// Seule exception à `TRY`, la livre turque : le bouton « TRY AGAIN » de la vraie page. Écrit une
// fois de plus que de boutons, le texte vient d'ailleurs et redevient une devise.
const RETRY = 'TRY AGAIN';
const retries = every.filter(e => e.localName === 'button' && text(e) === RETRY && shown(e, 0)).length;
const onlyRetries = page.split(RETRY).length - 1 === retries;
const isRetry = (line, i) => onlyRetries && line.includes(RETRY)
    && [line.replaceAll(RETRY, ' '), lines[i - 1] ?? '', lines[i + 1] ?? ''].every(l => !digit.test(l) && !money.test(l));
const known = (line, i) => {
    if (isRetry(line, i)) return true;
    if (wording.test(lines[i - 1] ?? '')) return false;
    if (isTitle(line)) return true;
    if (money.test(line) || near(i, l => money.test(l) && !isTitle(l))) return false;
    return copyright.test(line) || (alone.has(line.toLowerCase()) && (email.test(line) || (account.test(line) && !wording.test(line))));
};

// Mention légale qui engage l'utilisateur (âge, CLUF). Son texte est rendu entier, pour être
// comparé mot pour mot ; son nombre n'est toléré ici que parce que cette comparaison est exigée.
const isNotice = line => line.length >= 60 && /\bans\b|\bâge|CLUF|licence|affirm|certif/i.test(line);
const notices = lines.filter(isNotice).map(line =>
    every.some(e => clean(e.innerText ?? '') === line && shown(e, 0)) ? line.slice(0, 2000) : '');

// Raison d'un refus pour le journal : balise, forme et condition manquante, jamais le texte. Le mot
// d'une devise vient de la liste ci-dessus.
const tag = e => !e ? '?' : e.localName.includes('-') ? 'composant' : e.localName;
const why = (line, i) => {
    const from = `texte <${tag(every.findLast(e => clean(e.innerText ?? '') === line))}>`;
    const coin = money.exec(line);
    if (coin) return `${from} devise ${coin[0].toLowerCase()}`;
    if (!account.test(line) && !email.test(line)) return `${from} nombre`;
    const lack = wording.test(line) || wording.test(lines[i - 1] ?? '') ? 'libellé'
        : near(i, l => money.test(l)) ? 'devise voisine' : 'plusieurs textes';
    return `${from} nom, ${lack}`;
};

const amounts = [];
// Des nombres par motif, sans contenu : de quoi comprendre un refus sans lire la page.
const unknown = {};
// `samples` ne sort pas : seul le relevé de diagnostic s'en sert, après masquage.
const samples = [];
const odd = (why, sample = '') => { unknown[why] = (unknown[why] ?? 0) + 1; samples.push([why, sample]); };
if (/[\p{Cf}\p{Co}\p{Cn}]/u.test(page)) odd('invisible');
lines.forEach((line, i) => {
    if (!digit.test(line) && !money.test(line)) return;
    if (isNotice(line) && !money.test(line)) return;
    const mine = private.test(lines[i - 1] ?? '') && lines[i - 1] !== title && /[1-9]/.test(line);
    if (amount.test(line) && !mine) amounts.push(line.slice(0, 40));
    else if (!known(line, i)) odd(why(line, i), line);
});

const opaque = e => {
    // Un composant fermé ne se laisse pas lire. Un élément ordinaire affiche ce qu'on y met ;
    // l'hôte d'un composant, non. L'ajout est retiré dans le même tour, sans être affiché.
    if (e.shadowRoot || !shown(e, 0)) return false;
    if (e.localName.includes('-')) return e.matches(':defined');
    if (!/^(?:article|aside|blockquote|div|footer|h[1-6]|header|main|nav|p|section|span)$/.test(e.localName) || clean(e.innerText)) return false;
    if ([...e.children].some(c => c.getClientRects().length)) return false;
    const probe = document.createElement('span');
    probe.textContent = 'x';
    e.append(probe);
    const hosted = probe.getClientRects().length === 0;
    probe.remove();
    return hosted;
};
for (const e of every) {
    const style = getComputedStyle(e);
    if (style.textDecorationLine.includes('line-through') && shown(e, 0) && digit.test(e.textContent)) odd(`texte barré <${tag(e)}>`, e.textContent);
    for (const side of ['::before', '::after', '::marker']) {
        const content = getComputedStyle(e, side).content;
        if (/counter|attr\(/.test(content) || digit.test(content.replace(/^url\(.*\)$/, '')) || money.test(content)) odd(`css ${side} <${tag(e)}>`, content);
    }
    if (e.matches('input:not([type=hidden]):not([type=checkbox]):not([type=radio]), textarea, select') && shown(e, 0)
        && (digit.test(e.value ?? '') || digit.test(e.placeholder ?? ''))) odd(`champ <${tag(e)}>`, e.value || e.placeholder);
    if (e.localName === 'details' && !e.open && (digit.test(e.textContent) || money.test(e.textContent))) odd(`replié <${tag(e)}>`, e.textContent);
    if (e.localName === 'img' && money.test(e.alt) && !isTitle(clean(e.alt))) odd('attribut alt <img>', e.alt);
    if (e.localName === 'canvas' && shown(e, 0)) odd('dessin <canvas>');
    if (opaque(e)) odd(`fermé <${tag(e)}>`);
}

const finals = [...document.querySelectorAll('button')].filter(b => text(b) === ARGS.button);
const order = {
    langs,
    offers: location.pathname.endsWith('/purchase') ? new URLSearchParams(location.search).getAll('offers') : [],
    titled: lines.includes(title),
    amounts,
    unknown,
    notices,
    frames: every.filter(e => e.matches('iframe, frame, object, embed') && shown(e, 0) && !/^https:\/\/(?:[a-z0-9-]+\.)*hcaptcha\.com\//.test(e.src ?? '')).length,
    buttons: finals.length,
    enabled: finals.length === 1 && !finals[0].disabled,
    boxes: every.filter(e => e.matches('input[type=checkbox], input[type=radio]')).length,
    cookies: buttons.filter(isCookie).length,
    asks: buttons.filter(b => /accept/i.test(text(b)) && !isCookie(b)).length,
};

return {
    order: { ...order, offers: order.offers.length, notices: order.notices.map(n => ({ caracteres: [...n].length, empreinte: fnv(n), forme: mask(n) })) },
    unexplained: samples.map(([rule, sample]) => {
        const i = lines.indexOf(sample);
        const e = every.findLast(e => clean(e.innerText ?? '') === sample);
        return {
            rule, form: mask(sample), before: mask(lines[i - 1]), after: i < 0 ? '' : mask(lines[i + 1]),
            copies: lines.filter(l => l === sample).length,
            children: e?.childNodes.length ?? null, parent: e ? tag(e.parentElement) : null,
            same_as_text: e ? clean(e.textContent) === sample : null, alone: alone.has(sample.toLowerCase()),
        };
    }),
    lines: lines.map(mask),
};
};
const states = [];
const start = performance.now();
while (performance.now() - start < 8000) {
    const title = TITLES.find(t => document.body.innerText.split('\n').some(l => l.trim() === t)) ?? '';
    let state;
    try { state = { titre: TITLES.indexOf(title), ...look({ title, button: 'Ajouter à la bibliothèque' }) }; }
    catch (e) { state = { erreur: e.name }; }
    if (JSON.stringify(state) !== JSON.stringify(states.at(-1)?.state)) states.push({ ms: Math.round(performance.now() - start), state });
    await new Promise(r => setTimeout(r, 400));
}
return { largeur: innerWidth, hauteur: innerHeight, langue: document.documentElement.lang, visibilite: document.visibilityState, depuis: Math.round(start), etats: states };
