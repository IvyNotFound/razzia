// Relevé des lignes affichées de la bibliothèque. Aucune classe CSS : seulement les liens, l'ordre
// des textes et les libellés d'accessibilité. Rust interprète.
const clean = s => (s ?? '').replace(/\s+/g, ' ').trim();
const shown = e => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && e.getClientRects().length > 0;
const leaves = e => [...e.querySelectorAll('*')].filter(x => shown(x) && !x.closest('svg') && [...x.childNodes].some(n => n.nodeType === 3 && n.data.trim())).map(x => clean(x.textContent));
const main = document.querySelector('main');
const links = [...(main?.querySelectorAll('a[href]') ?? [])].filter(a => shown(a) && /^\/home\/library\/.+/.test(a.pathname) && a.origin === location.origin);
const captcha = [...document.querySelectorAll('iframe[src*="hcaptcha.com"], iframe[src*="recaptcha"], iframe[src*="challenges.cloudflare.com"], iframe[src*="arkoselabs.com"]')]
    .some(f => shown(f) && f.getBoundingClientRect().width > 60);
return {
    path: location.pathname,
    page: Number(new URLSearchParams(location.search).get('page') ?? 1),
    captcha: captcha || typeof window._cf_chl_opt !== 'undefined',
    login: [...document.querySelectorAll('a[href]')].some(a => shown(a) && a.pathname.startsWith('/self-service/login')),
    empty: !!main?.querySelector('#empty-search-title'),
    pages: [...(main?.querySelectorAll('a[href*="page="]') ?? [])].map(a => Number(new URL(a.href).searchParams.get('page'))).filter(Number.isInteger),
    rows: links.map(a => {
        // L'avertissement d'expiration est affiché à côté du lien, dans la même ligne.
        const row = a.parentElement, alone = row.querySelectorAll('a[href]').length === 1;
        return {
            path: a.pathname, texts: leaves(a), notes: alone ? leaves(row).slice(leaves(a).length) : [],
            labels: [...a.querySelectorAll('[aria-label], [title], img[alt], svg > title')].map(e => clean(e.getAttribute('aria-label') ?? e.getAttribute('title') ?? e.getAttribute('alt') ?? e.textContent)).filter(Boolean),
        };
    }),
};
