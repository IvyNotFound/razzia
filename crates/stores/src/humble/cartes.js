// Lignes affichées de la bibliothèque. Aucune classe CSS : seulement les liens, l'ordre des textes
// et les libellés d'accessibilité. Rust interprète.

// La liste dépasse l'écran : `shown` refuserait les lignes du bas.
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const texts = e => [...e.querySelectorAll('*')].filter(x => drawn(x) && !x.closest('svg') && [...x.childNodes].some(n => n.nodeType === 3 && n.data.trim())).map(text);
const main = document.querySelector('main');
const links = [...(main?.querySelectorAll('a[href]') ?? [])].filter(a => drawn(a) && a.origin === location.origin && /^\/home\/library\/.+/.test(a.pathname));
return {
    path: location.pathname,
    page: Number(new URLSearchParams(location.search).get('page') ?? 1),
    // La page affiche aussi « aucun résultat » avant de charger, et après une erreur.
    empty: !!main?.querySelector('#empty-search-title'),
    answered: performance.getEntriesByType('resource').some(e => e.initiatorType === 'fetch' && e.responseStatus === 200 && new URL(e.name).pathname === location.pathname),
    failed: !!document.querySelector('[data-sonner-toast][data-type="error"]'),
    pages: [...(main?.querySelectorAll('a[href*="page="]') ?? [])].map(a => Number(new URL(a.href).searchParams.get('page'))).filter(Number.isInteger),
    rows: links.map(a => {
        // L'avertissement d'expiration est à côté du lien, dans la même ligne.
        const row = a.parentElement, alone = row.querySelectorAll('a[href]').length === 1, inside = texts(a);
        return {
            path: a.pathname, texts: inside, notes: alone ? texts(row).filter(t => !inside.includes(t)) : [],
            labels: [...a.querySelectorAll('[aria-label], [title], img[alt], svg > title')]
                .map(e => (e.getAttribute('aria-label') ?? e.getAttribute('title') ?? e.getAttribute('alt') ?? e.textContent).trim()).filter(Boolean),
        };
    }),
};
