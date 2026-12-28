// Lecture seule de la bibliothèque Humble, depuis la page. Corps de fonction asynchrone.
//
// ARGS : { max, pause }. Ne rend que des noms de champs, des types et des nombres : ni clé, ni
// identifiant, ni titre, ni e-mail. Un nom ou une valeur n'est écrit que s'il figure déjà dans le
// code public du site ; sinon il est remplacé par « ? ».
const wait = ms => new Promise(r => setTimeout(r, ms));
const stop = why => { throw { arret: why }; };

// Le contenu de la page est une suite de lignes `<id>:<json>` ou `<id>:T<octets>,<texte>`.
const rows = html => {
    const doc = new DOMParser().parseFromString(html, 'text/html');
    let flow = '';
    for (const s of doc.scripts) {
        const m = /^\s*self\.__next_f\.push\((\[1,[\s\S]*\])\)\s*;?\s*$/.exec(s.textContent);
        if (m) try { flow += JSON.parse(m[1])[1]; } catch {}
    }
    const bytes = new TextEncoder().encode(flow), read = new TextDecoder();
    const out = [];
    let at = 0;
    while (at < bytes.length) {
        const colon = bytes.indexOf(58, at);
        if (colon < 0) break;
        if (bytes[colon + 1] === 84) {
            const comma = bytes.indexOf(44, colon);
            const size = parseInt(read.decode(bytes.subarray(colon + 2, comma)), 16);
            if (!(size >= 0)) break;
            at = comma + 1 + size;
            continue;
        }
        const end = bytes.indexOf(10, colon);
        const raw = read.decode(bytes.subarray(colon + 1, end < 0 ? bytes.length : end));
        try { out.push(JSON.parse(raw)); } catch {}
        at = end < 0 ? bytes.length : end + 1;
    }
    return out;
};
const visit = (v, seen, parent = null) => {
    if (!v || typeof v !== 'object') return;
    if (!Array.isArray(v)) seen(v, parent);
    for (const child of Object.values(v)) visit(child, seen, Array.isArray(v) ? parent : v);
};

let reads = 0;
const load = async path => {
    let r;
    try { r = await fetch(path, { method: 'GET', redirect: 'error', cache: 'no-store' }); } catch { stop('réseau, redirection ou filtre'); }
    reads += 1;
    if (r.headers.get('cf-mitigated')) stop('anti-bot');
    if (!r.ok) stop('refus ' + r.status);
    return r.text();
};

// Vocabulaire public : les scripts du site, sans rien du compte.
const words = new Set(), actions = new Set();
const learn = async html => {
    for (const [src] of html.matchAll(/\/_next\/static\/chunks\/[\w.~-]+\.js/g)) {
        if (learn.done.has(src)) continue;
        learn.done.add(src);
        const r = await fetch(src).catch(() => null);
        if (!r?.ok) continue;
        const code = await r.text();
        for (const [w] of code.matchAll(/[A-Za-z_][A-Za-z0-9_]{1,40}/g)) words.add(w);
        for (const [, name] of code.matchAll(/createServerReference\)\("[0-9a-f]+",[^)]{0,200}"([A-Za-z]{3,60})"\)/g)) actions.add(name);
    }
};
learn.done = new Set();

const plain = /^[a-z]+(?:[A-Z][a-z0-9]*)*$|^[a-z]+(?:_[a-z]+)*$/;
const field = k => plain.test(k) && k.length <= 40 && words.has(k) ? k : '?';
const label = v => typeof v !== 'string' ? String(v === null || v === undefined ? 'absent' : typeof v)
    : v.length <= 30 && /^[A-Za-z_-]+$/.test(v) && v.split('-').every(w => words.has(w)) ? v : '?';
const type = v => v === null ? 'null' : Array.isArray(v) ? 'liste' : typeof v === 'object' ? 'objet'
    : typeof v !== 'string' ? typeof v : v === '' ? 'texte vide' : /^\d{4}-\d\d-\d\d(T|$)/.test(v) ? 'date' : 'texte';
const shapes = {};
const shape = (name, v, depth = 0) => {
    const into = shapes[name] ??= {};
    for (const [k, child] of Object.entries(v)) {
        const at = field(k), t = type(child);
        const count = into[at] ??= {};
        count[t] = (count[t] ?? 0) + 1;
        if (depth < 3 && t === 'objet') shape(name + '.' + at, child, depth + 1);
    }
};
const tally = (into, key) => { into[key] = (into[key] ?? 0) + 1; };

try {
    const html = await load('/home/library');
    await learn(html);
    const items = new Map(), holders = [], lines = rows(html), user = {};
    visit(lines, (o, parent) => {
        if ('user' in o) tally(user, type(o.user));
        if (typeof o.id !== 'string' || !('deliveryMethods' in o || 'entitlements' in o || 'itemType' in o)) return;
        items.set(o.id, o);
        if (parent && !holders.includes(parent)) holders.push(parent);
    });
    const kinds = {};
    for (const item of items.values()) {
        tally(kinds, label(item.itemType) + ' / ' + label(item.type));
        shape('element', item);
    }
    // Nombres seulement : total et pages, pour savoir si la première page suffit.
    const pages = {};
    for (const h of holders) for (const [k, v] of Object.entries(h)) {
        if (typeof v === 'number' || typeof v === 'boolean') pages[field(k)] = v;
        else pages[field(k)] = type(v) + (Array.isArray(v) ? ' de ' + v.length : '');
    }

    const keys = new Map();
    const collect = data => visit(data, o => {
        if (o.redemptionData && typeof o.redemptionData === 'object' && typeof o.id === 'string') keys.set(o.id, o);
    });
    collect([...items.values()]);
    const inList = keys.size;

    // Quelques éléments de chaque sorte, dans l'ordre, sans dépasser le plafond.
    const groups = {};
    for (const item of items.values()) (groups[String(item.itemType) + item.type] ??= []).push(item);
    const chosen = [];
    for (let i = 0; chosen.length < ARGS.max && Object.values(groups).some(g => g[i]); i++)
        for (const g of Object.values(groups)) if (g[i] && chosen.length < ARGS.max) chosen.push(g[i]);
    let empty = 0, end = 'complet';
    try {
        for (const item of chosen) {
            await wait(ARGS.pause);
            const group = item.itemType === 'entitlement-group' ? 'group/' : '';
            const page = await load('/home/library/' + group + encodeURIComponent(item.id));
            await learn(page);
            const data = rows(page), before = keys.size;
            collect(data);
            visit(data, o => { if (o.userLibraryItem && typeof o.userLibraryItem === 'object') shape('detail', o.userLibraryItem); });
            if (keys.size === before) empty += 1;
        }
    } catch (e) { end = e?.arret ?? 'erreur de lecture'; }

    const stores = {};
    for (const k of keys.values()) {
        shape('cle', k);
        const s = stores[label(k.keyIntegrationId) + ' / ' + label(k.type)] ??= {};
        const shown = typeof k.redemptionData.keyFormatted === 'string' && k.redemptionData.keyFormatted !== '';
        tally(s, 'cles');
        tally(s, shown || k.redeemedAt ? 'revelees' : 'non_revelees');
        if (shown) tally(s, 'texte_de_cle_dans_la_page');
        if (shown && !k.redeemedAt) tally(s, 'texte_sans_date_de_revelation');
        if (k.redeemedAt && !shown) tally(s, 'revelees_sans_texte');
        if (k.unavailableAfter) tally(s, 'avec_expiration');
        for (const flag of ['expired', 'redeemable', 'notGiftable', 'outOfStock', 'directRedeem', 'preOrdered']) if (k[flag] === true) tally(s, flag);
        if (k.giftStatus) tally(s, 'cadeau');
    }
    return {
        fin: end, lectures: reads, lignes: lines.length, utilisateur: user, elements: items.size, sortes: kinds, liste: pages,
        cles_dans_la_liste: inList, details_lus: chosen.length, details_sans_cle_nouvelle: empty, boutiques: stores, formes: shapes,
        actions_publiques: [...actions].filter(a => /redeem|reveal|gift|choice|entitlement|library/i.test(a)).sort(),
    };
} catch (e) { return { fin: e?.arret ?? 'erreur de lecture', lectures: reads }; }
