# Sources : résultats des tests

Tests du 2026-12-27, vers 18:06 UTC, **sans compte connecté**, depuis la France.

## Epic Games

| Endpoint | Résultat |
|---|---|
| `store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=fr&country=FR&allowCountries=FR` | 200, JSON |
| `store.epicgames.com/...` (page produit, `/free-games`, `/graphql`) en HTTP simple | 403, défi Cloudflare |

- Offre en cours : *Monument Valley 3*, du 27/12 16:00 au 28/12 16:00 UTC. Suivante : « Mystery Game 13 ».
- **Le prix du flux ne prouve rien.** Pendant les fêtes, l'offre est un emplacement générique : `offerType: OTHERS`, `originalPrice: 0`, `isCodeRedemptionOnly: true`. Le vrai jeu n'est relié que par `productSlug`.
- `discountPercentage: 0` signifie « gratuit » (0 % du prix reste à payer), pas « aucune remise ».
- Un « Mystery Game » a `productSlug: "[]"`.
- Le flux ne liste pas tous les jeux à -100 % : GamerPower en signale d'autres sur Epic, à confirmer auprès de la boutique.

## GOG

| Endpoint | Résultat |
|---|---|
| `www.gog.com/giveaway/api/get` | **404 alors qu'un cadeau est actif : ne pas utiliser** |
| `sections.gog.com/v1/pages/2f?countryCode=FR&locale=en-US&currencyCode=EUR` | 200, contient l'identifiant de la section `GIVEAWAY_SECTION` |
| `sections.gog.com/v1/pages/2f/sections/<sectionId>?...` | 200, produit et `endDate` |
| `www.gog.com/giveaway/status` | 401 sans session |
| `www.gog.com/userData.json` | 200, indique si la session est connectée |

- Cadeau en cours : *Memoria*, `endDate` 2026-12-28T16:00:59+02:00.
- D'après le script public de la page, l'ajout est un `POST www.gog.com/giveaway/claim` authentifié par un jeton `Bearer`. **Non testé** : l'appel ajoute réellement le jeu.
- **Le prix affiché reste payant pendant le cadeau** (1,99 €). Le panier facturerait donc le jeu ; seul le parcours « giveaway » est gratuit. Aucun total à 0 n'est lisible.

## Steam

| Endpoint | Résultat |
|---|---|
| `store.steampowered.com/search/results/?maxprice=free&specials=1&infinite=1&cc=FR` | 200, 4 résultats |
| `store.steampowered.com/api/appdetails?appids=<id>&cc=FR` | 200 |
| `store.steampowered.com/api/packagedetails?packageids=<id>` | 200 |
| `store.steampowered.com/dynamicstore/userdata/` | 200, listes vides sans session |

- Aucun **jeu** à conserver en ce moment : trois DLC à -100 %, et *Train Simulator Classic* (5,99 €), que la recherche renvoie à tort. Il faut filtrer sur `type: "game"` et sur le prix.
- Signature d'un cadeau à conserver : `price_overview.discount_percent: 100`, avec un paquet `is_free_license: true` à 0 centime, nommé « Limited Free Promotional Package ».
- Piège : `price_overview.final` garde le prix plein (699) malgré la remise de 100 %.

## GamerPower

`www.gamerpower.com/api/giveaways?platform=epic-games-store|gog|steam` : 200, JSON. Mélange jeux, DLC, bêtas et clés, avec des entrées périmées. Utilisable seulement comme signal. Lien actif obligatoire vers GamerPower.com.

## Projets étudiés et licences

| Projet | Licence | Usage |
|---|---|---|
| `vogler/free-games-claimer` | AGPL-3.0 | lecture seule, aucun code repris |
| `P-Adamiec/free-games-claimer-remaster` | AGPL-3.0 | lecture seule, aucun code repris |
| `Citrinate/FreePackages` | Apache-2.0 | lecture seule à ce stade |

SteamDB n'est pas utilisé : sa FAQ interdit le scraping.

## Parcours observés sur les pages (2026-12-27)

- **Steam** : la page d'un contenu à -100 % affiche « Free to keep when you get it before… », un prix final `0,--€` et un formulaire `POST freelicense/addfreelicense/` contenant le `subid`. Le total à 0 est donc lisible avant l'ajout.
- **GOG** : le bouton « Add to library » est visible sans connexion. Le texte associé vaut accord pour recevoir du marketing de GOG, y compris via ses partenaires ; il se retire ensuite dans « Privacy & settings ».
- **Epic** : l'état de connexion est exposé par `<egs-navigation isloggedin>`. Un jeu possédé affiche un bouton désactivé « Dans la bibliothèque ».

## Conditions d'utilisation

- **Steam** : l'accord de souscription, section 4.C, interdit les scripts, bots et macros pour interagir avec Steam.
- **Epic et GOG** : non vérifié, les pages refusent la lecture automatisée (403). À lire à la main.
