# Lane discovery

**Objectif :** trouver les jeux payants gratuits à conserver, et rien d'autre.

**Fichiers :** `crates/discovery/**`.

**Contrats :** implémente `Discovery` (`store.rs`), produit des `Offer` (`offer.rs`). HTTP seulement, aucune webview.

## À livrer

1. **Sources**, une par module, avec URL et champs regroupés : flux Epic, sections GOG, recherche Steam + `appdetails`, GamerPower. Tout est documenté avec les pièges dans `docs/sources.md` : relis-le en entier, puis revérifie chaque endpoint toi-même avant de construire dessus.
2. **Normalisation** : `product_ref` stable (slug Epic, identifiant GOG, `appid` Steam), dates converties en UTC (GOG renvoie un décalage `+02:00`), prix en centimes, URL en `https` sur le domaine de la boutique seulement. Un titre ou une URL venant d'une source externe est une donnée non fiable.
3. **Filtre « à conserver »** : jeux seulement. Écarter DLC, démos, bêtas, clés, free-to-play permanents et week-ends gratuits. Dans le doute, rejeter.
   - Steam : `type == "game"`, `discount_percent == 100`, et un paquet `is_free_license` à 0 centime ; `claim_ref` = son `subid`.
   - Epic : `discountPercentage: 0` signifie gratuit. Un emplacement « Mystery Game » devient `OfferKind::Mystery`. Hors du flux officiel : `Confirmation::NeedsStorePage`.
   - GOG : une `GIVEAWAY_SECTION` non expirée.
4. **Recoupement et dédoublonnage** : GamerPower signale, la boutique confirme. Résoudre ses liens de redirection vers la page de la boutique sans jamais sortir de la liste de domaines. Même jeu vu par deux sources : une offre, deux `SourceId`.
5. **`confirm`** : interroge la boutique au moment de l'appel, sans cache.
6. **Robustesse** : délais d'attente, taille de réponse bornée, une source en panne n'empêche pas les autres. Client identifié par un nom générique (`razzia/<version>`), sans aucune donnée de l'utilisateur. Pas de nouvelle tentative immédiate.

## Critères d'acceptation

Tests sur réponses enregistrées, nettoyées et réduites à l'utile, dans `crates/discovery/tests/fixtures/`. Aucun test ne touche le réseau ; ajoute un exemple `cargo run -p razzia-discovery --example live` pour l'essai réel et donne sa sortie dans le rapport. Obligatoires : week-end gratuit pris pour un cadeau, DLC à -100 %, *Train Simulator Classic* renvoyé à tort par la recherche, mystery game, offre expirée, prix GOG catalogue toujours payant, JSON tronqué, champ manquant, 403, 404, délai dépassé, doublon entre sources, entrée GamerPower périmée.
