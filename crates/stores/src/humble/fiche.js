// Fiche ouverte devant l'utilisateur. Ne clique jamais. Ne rend que ce qui a la forme d'une clé et
// les liens sortants : tout le reste de la page y reste.
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const all = [...(document.querySelector('main')?.querySelectorAll('*') ?? [])].filter(drawn);
return {
    path: location.pathname,
    keys: all.filter(e => e.children.length === 0).map(e => (e.localName === 'input' ? e.value : e.textContent).trim())
        .filter(s => /^[A-Z0-9]{4,6}(?:-[A-Z0-9]{4,6}){2,5}$/.test(s)),
    links: all.filter(e => e.localName === 'a' && e.href && e.origin !== location.origin).map(a => a.href),
};
