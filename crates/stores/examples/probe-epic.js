// Generated from `src/epic.rs`, do not edit: RAZZIA_PROBE=1 cargo test -p razzia-stores probe
// Probe of the Epic order page, read-only. No click.
//
// Asynchronous function body, to be run on store.epicgames.com/purchase. Returns every distinct
// state of the page, with its time in milliseconds. Texts are masked: letters as x or X, digits as
// 9 (0 stays 0), email addresses removed. Add the French title of the game if it is missing.
const TITLES = ['Bunnyhop', 'Together After Dark', 'Wondering Heart', 'Messager des morts', 'Pinlody Midnight Gold'];
const shown = (e, min) => {
    const r = e.getBoundingClientRect();
    return r.width > min && r.height > min && r.bottom > 0 && r.right > 0
        && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
};
const text = e => (e?.textContent ?? '').replace(/\s+/g, ' ').trim();
// `serde_json` sorts the fields, the page does not: the order must not matter.
const sorted = (_, v) => v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => a < b ? -1 : 1)) : v;
const same = (a, b) => JSON.stringify(a, sorted) === JSON.stringify(b, sorted);
const mask = s => String(s ?? '').replace(/\s+/g, ' ').trim().slice(0, 80)
    .replace(/\S+@\S+/g, '@')
    .replace(/\p{L}/gu, c => c !== c.toLowerCase() ? 'X' : 'x')
    .replace(/[1-9]/g, '9')
    .replace(/[^\P{N}0-9]/gu, 'N')
    .replace(/[\p{Cf}\p{Co}\p{Cn}]/gu, c => '<U+' + c.codePointAt(0).toString(16) + '>')
    .replace(/@/g, '<email>');
// Same computation as `proof::fingerprint`.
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
// In letters, whole words only: "Europe" is not a currency, "12euros" holds one.
const money = /\p{Sc}|(?<!\p{L})(?:euros?|dollars?|centimes?|EUR|USD|GBP|CHF|CAD|AUD|NZD|PLN|SEK|NOK|DKK|CZK|HUF|RON|BGN|TRY|JPY|CNY|KRW|BRL|MXN|kr|zł|kč|ft|lei|лв)(?!\p{L})/iu;
const priced = new RegExp(`\\p{Sc}|\\p{N}\\s*(?:${money.source})|(?:${money.source})\\s*\\p{N}|\\d[.,]\\d`, 'iu');
// *Euro Truck Simulator 2* holds a currency, but no amount.
const isTitle = s => s === title && !priced.test(s);
const wording = /^(?:sous|total|prix|montant|reste|pay|paiement|somme|solde|carte|livraison|abonnement|frais|taxe|tva|remise|achat|facture|commande|mensu|annu|price|amount|due|fee|tax|sub)/i;
const account = /^\p{L}{4,}[\p{L}\p{N}_-]*$/u;
const email = /^[a-z0-9][a-z0-9._+-]*@(?:[a-z0-9-]+\.)+[a-z]{2,}$/i;
const copyright = /^(?:copyright\s*)?©\s*(?:19|20)\d\d(?:\s*[-–]\s*(?:19|20)\d\d)?(?![\p{N}.]|,\p{N})\P{N}*$/iu;
// A line made of several glued elements is not a name: `Sous-total` and `12` read as
// "Sous-total12". Every text of the page is therefore also collected separately, ignoring case:
// the line is read as the style displays it.
const alone = new Set();
for (const root of roots) {
    const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) alone.add(clean(walk.currentNode.data).toLowerCase());
}
const near = (i, test) => [lines[i - 1], lines[i + 1]].some(l => l !== undefined && test(l));
// The only exception to `TRY`, the Turkish lira: the real page's "TRY AGAIN" button. Written once
// more than there are buttons, the text comes from elsewhere and is a currency again.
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

// Legal notice that binds the user (age, EULA). Its text is returned in full, to be compared word
// for word; its number is only tolerated here because that comparison is required.
const isNotice = line => line.length >= 60 && /\bans\b|\bâge|CLUF|licence|affirm|certif/i.test(line);
const notices = lines.filter(isNotice).map(line =>
    every.some(e => clean(e.innerText ?? '') === line && shown(e, 0)) ? line.slice(0, 2000) : '');

// Reason of a refusal for the log: tag, shape and missing condition, never the text. The word of a
// currency comes from the list above.
const tag = e => !e ? '?' : e.localName.includes('-') ? 'component' : e.localName;
const why = (line, i) => {
    const from = `text <${tag(every.findLast(e => clean(e.innerText ?? '') === line))}>`;
    const coin = money.exec(line);
    if (coin) return `${from} currency ${coin[0].toLowerCase()}`;
    if (!account.test(line) && !email.test(line)) return `${from} number`;
    const lack = wording.test(line) || wording.test(lines[i - 1] ?? '') ? 'label'
        : near(i, l => money.test(l)) ? 'nearby currency' : 'several texts';
    return `${from} name, ${lack}`;
};

const amounts = [];
// Numbers by reason, without content: enough to understand a refusal without reading the page.
const unknown = {};
// `samples` never leaves: only the diagnostic probe uses it, once masked.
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
    // A closed component cannot be read. An ordinary element displays what is put in it; the host
    // of a component does not. The addition is removed in the same turn, without being displayed.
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
    if (style.textDecorationLine.includes('line-through') && shown(e, 0) && digit.test(e.textContent)) odd(`struck text <${tag(e)}>`, e.textContent);
    for (const side of ['::before', '::after', '::marker']) {
        const content = getComputedStyle(e, side).content;
        if (/counter|attr\(/.test(content) || digit.test(content.replace(/^url\(.*\)$/, '')) || money.test(content)) odd(`css ${side} <${tag(e)}>`, content);
    }
    if (e.matches('input:not([type=hidden]):not([type=checkbox]):not([type=radio]), textarea, select') && shown(e, 0)
        && (digit.test(e.value ?? '') || digit.test(e.placeholder ?? ''))) odd(`field <${tag(e)}>`, e.value || e.placeholder);
    if (e.localName === 'details' && !e.open && (digit.test(e.textContent) || money.test(e.textContent))) odd(`collapsed <${tag(e)}>`, e.textContent);
    if (e.localName === 'img' && money.test(e.alt) && !isTitle(clean(e.alt))) odd('alt attribute <img>', e.alt);
    if (e.localName === 'canvas' && shown(e, 0)) odd('drawing <canvas>');
    if (opaque(e)) odd(`closed <${tag(e)}>`);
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
    order: { ...order, offers: order.offers.length, notices: order.notices.map(n => ({ length: [...n].length, fingerprint: fnv(n), form: mask(n) })) },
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
    try { state = { title: TITLES.indexOf(title), ...look({ title, button: 'Ajouter à la bibliothèque' }) }; }
    catch (e) { state = { error: e.name }; }
    if (JSON.stringify(state) !== JSON.stringify(states.at(-1)?.state)) states.push({ ms: Math.round(performance.now() - start), state });
    await new Promise(r => setTimeout(r, 400));
}
return { width: innerWidth, height: innerHeight, language: document.documentElement.lang, visibility: document.visibilityState, since: Math.round(start), states };
