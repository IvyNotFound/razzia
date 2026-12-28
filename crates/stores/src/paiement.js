// La page de validation montre-t-elle un montant ou un moyen de paiement ? Dans le doute, oui. Les
// menus sont écartés : ils affichent le solde du compte sur toutes les pages.
const drawn = e => e.getClientRects().length > 0 && e.checkVisibility({ opacityProperty: true, visibilityProperty: true });
const menu = 'header, nav, footer, [role=navigation], [role=banner], [role=contentinfo]';
const fields = [...document.querySelectorAll('input[autocomplete^="cc-"], input[name*="card" i], iframe[src*="pay" i], iframe[src*="adyen" i], iframe[src*="stripe" i], iframe[src*="braintree" i]')].some(drawn);
const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
let words = '';
while (walk.nextNode()) {
    const e = walk.currentNode.parentElement;
    if (e && !e.closest(menu + ', script, style, template, noscript') && drawn(e)) words += ' ' + walk.currentNode.data;
}
const amount = /\p{Sc}\s*\d|\d\s*\p{Sc}|\d\s*(?:EUR|USD|GBP|CHF|CAD|AUD|euros?|dollars?)(?!\p{L})|(?<!\p{L})(?:EUR|USD|GBP|CHF|CAD|AUD)\s*\d/iu;
const means = /paypal|visa|mastercard|american express|carte (?:bancaire|de crédit)|(?:credit|debit) card|(?:moyen|mode)s? de paiement|payment method|kreditkarte|zahlungs/i;
return fields || amount.test(words.replace(/\s+/g, ' ')) || means.test(words);
