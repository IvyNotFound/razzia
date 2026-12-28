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

## Prototype WebView2, comptes connectés (2026-12-27)

Connexions faites par l'auteur dans les fenêtres du prototype. Relectures faites après relance de l'application, fenêtre cachée, **sans aucun clic d'ajout**.

| | GOG | Steam | Epic |
|---|---|---|---|
| Connexion dans WebView2 | oui | oui | oui, hCaptcha présent sur la page mais non bloquant |
| Session conservée après relance de l'application | oui | oui | oui |
| Possession lue | `/user/data/games` | `dynamicstore/userdata` | bouton de la page produit |
| Dernier bouton atteint | « Add to library » | « Ajouter au compte » | « Ajouter à la bibliothèque » |
| Total à 0 lisible | non | oui (`0,--€`) | oui (`0,00 €`) |
| Commande de l'application appelée depuis la page | refusée | refusée | refusée |

Non testé : session après redémarrage du PC, connexion via Google, durée de vie réelle des sessions, ajout réel.

### Epic : parcours détaillé

- La page produit affiche `-100 %`, l'ancien prix barré, « Gratuit » et la date de fin. Cela distingue un cadeau d'un jeu gratuit permanent.
- `offerId` et `sandboxId` se lisent dans les données de rendu du bouton « Obtenir ».
- `store.epicgames.com/purchase?offers=1-<sandboxId>-<offerId>` ouvre directement la commande, avec le total et le bouton final.
- hCaptcha est chargé sur cette page mais invisible avant le clic. **Inconnu : se déclenche-t-il au clic ?** Des utilisateurs de projets existants le signalent.
- D'autres jeux à -100 % existent hors du flux officiel (trois vérifiés), d'où l'intérêt du recoupement GamerPower.

### GOG : preuve de gratuité sans total

Avant l'ajout, toutes ces conditions doivent être vraies, sinon abandon :

1. l'API des sections annonce un seul cadeau, non expiré ;
2. le bandeau de la page désigne le même jeu (même `slug`, même titre) et propose « Add to library » ;
3. le bandeau ne contient aucun lien vers le panier ou le paiement, et l'application bloque ces pages.

Après l'ajout : l'identifiant est dans `/user/data/games`, et la commande a `total.isZero` vrai dans `/account/settings/orders/data`. Que le cadeau crée bien une commande reste à confirmer au premier ajout réel.

### GOG : marketing

Les abonnements sont des cases lisibles dans `/account/settings/subscriptions`. Parcours prévu : relever leur état, ajouter le jeu, relire, décocher seulement celles que l'ajout a cochées, puis relire pour vérifier. En cas d'échec : « action requise ». Le retrait lui-même n'est pas encore testé.

## Premier ajout réel : *Memoria* sur GOG (2026-12-27)

Fait avec l'accord de l'auteur, en un seul clic, après les huit vérifications de `prototype/sondes/gog-ajout.js`.

| Question | Réponse |
|---|---|
| Le cadeau crée-t-il une commande ? | Oui, `status: purchase`, `total.isZero: true`, `0.00 EUR`, visible aussitôt |
| Quand le jeu apparaît-il dans `/user/data/games` ? | Environ une minute après la commande : relire plusieurs fois avant de conclure |
| Quels abonnements l'ajout active-t-il ? | Exactement deux : « Trusted Partners » et « Promotions and hot deals » |
| Peut-on les retirer automatiquement ? | Oui, en décochant les cases ; état d'origine confirmé par une relecture dans une nouvelle instance |

- Chaque abonnement e-mail a un identifiant stable, visible dans l'attribut de changement de sa case : `changeSubscriptionChannel('<uuid>')`. L'enregistrement est immédiat, sans bouton. Partenaires : `5353f0f4-3c06-11ee-b0fc-fa163ec9fc5f`. Promotions : `6c689b94-18f1-11ea-9c45-00163e4e09cc`.
- **La réponse au clic s'est perdue** : le prototype attendait 20 s au plus, moins que la sonde. Le clic avait pourtant eu lieu. Le connecteur doit rendre la main juste après le clic et laisser `owns` conclure.
- Avant et après : comparer toutes les cases, ne rétablir que celles que l'ajout a changées.

## Premier ajout réel : *The Seven Enchantments* sur Epic (2026-12-27)

Fait avec l'accord de l'auteur, en un seul clic, après les six vérifications de `prototype/sondes/epic-ajout.js`.

| Question | Réponse |
|---|---|
| Un captcha apparaît-il au clic final ? | Non, sur cet essai. Un seul essai ne garantit rien pour la suite |
| Que se passe-t-il après le clic ? | Epic affiche « Informations sur le droit de rétractation », avec « J'accepte » et « Annuler ». L'auteur l'a accepté lui-même cette fois |
| Le jeu est-il possédé ? | Oui, la page produit affiche « Dans la bibliothèque » |

- L'auteur a choisi d'automatiser « J'accepte ». Seul le texte reconnu par `proof::is_epic_withdrawal_waiver` est accepté, après un total vérifié à 0. Tout autre texte : `action_required` / `accept_terms`.
- La page de commande contient ce texte **avant** le clic, sous les clés `eu.waiver.title` et `eu.waiver.content` (`prototype/sondes/epic-renonciation.js`). Le connecteur le vérifie donc avant de cliquer, puis vérifie que la fenêtre affichée est bien celle-là. Retirer le lien « En savoir plus » avant la comparaison.
- L'empreinte porte sur la version française : ouvrir Epic en `/fr/`.
- L'enchaînement complet clic, puis « J'accepte » automatique, n'est pas encore testé.

## Steam : API JSON du magasin (2026-12-27)

Remplace la recherche HTML et `appdetails`. Sans clé ni compte, et sans documentation officielle connue.

- `api.steampowered.com/IStoreQueryService/Query/v1` liste les promotions gratuites (`only_free_items`, `min_discount_percent: 1`). Un filtre non reconnu est ignoré sans erreur : au-delà de 100 résultats, la source est déclarée en panne.
- `api.steampowered.com/IStoreBrowseService/GetItems/v1` confirme : `is_free_to_keep`, `free_to_keep_ends` (UTC), `packageid`, prix final et d'origine.
- `type: 0` désigne un jeu, `4` un DLC. `is_free` et `is_free_temporarily` sont trompeurs : vrais pour un jeu vendu 5,99 €.
- Pas encore observé : un vrai jeu à conserver, ni un week-end gratuit.

## Commande Epic : vraie page, application installée (2026-12-27)

- Sous le bouton final, une mention légale dit que l'utilisateur affirme avoir plus de 18 ans, avec un lien vers le CLUF. 204 caractères, empreinte FNV-1a `4546f6e370190edc`, identique sur deux offres. L'auteur accepte que razzia la confirme pour lui.
- Le titre est traduit sur la commande (« Messager des morts »), alors que la page produit et GamerPower donnent le titre anglais.
- Un écran de défi est présent mais invisible (`visibility: hidden`). Il contient l'adresse IP de l'utilisateur : ne jamais journaliser le texte de cette page.

## Premier ajout automatique Epic par l'application (2026-12-28)

*Bunnyhop*, build d'essai limité à cette offre, auteur présent. Total `0,00 €` vérifié, clic unique, renonciation reconnue (2 boutons, 1 titre, 4 lignes) et acceptée, possession relue 9 s après la fin de la tentative. Aucun captcha. Les quatre autres offres sont restées en simulation.

## Premier ajout automatique Steam par l'application (2026-12-28)

*The Holiday Express* (DLC, `222621`, lot `1998885`), build d'essai limité à cette offre, auteur présent. Un seul clic, notification d'ajout environ 6 s plus tard. Avant cela, la simulation avec le vrai compte s'était arrêtée au même endroit sur les trois DLC offerts.

| Question | Réponse |
|---|---|
| La connexion passe-t-elle dans la fenêtre de razzia ? | Oui, sans rien débloquer sous `checkout.steampowered.com` |
| La page d'un compte connecté diffère-t-elle de la page publique ? | Non pour l'encadré : un formulaire gratuit, deux montants, un bouton, aucun champ |
| Une page d'âge ou un captcha apparaît-il ? | Non, sur cet essai. Un seul essai ne garantit rien pour la suite |
| Que se passe-t-il au clic ? | La page du produit est quittée. Le texte de la réponse n'est pas relevé |

- L'encadré gratuit est `form[name=add_to_cart_<subid>]`, vers `freelicense/addfreelicense/`. Les encadrés voisins sont payants (« Acheter avec les DLC requis »).
- **Piège** : le bouton appelle `addToCart(<subid>)`. Si ce formulaire manque ou n'est pas gratuit, la même fonction ajoute au panier par `IAccountCartService`, sans passer par `/cart`. Le connecteur exige le formulaire par son nom et bloque ce service.
- La page affiche un avis « nécessite le jeu de base ». L'auteur ne le possédait pas : l'ajout est passé quand même.
- Possession : `dynamicstore/userdata`, par `rgOwnedApps` ou `rgOwnedPackages`. Laquelle des deux a répondu n'est pas journalisé.

## Steam : ce que la boutique répond après le clic (2026-12-28)

- **Refus réel**, vu par l'auteur sur `5557680` (lot `1999404`) : fil d'Ariane « Accueil > Oups ! », titre « Oups ! », « Une erreur est survenue lors du traitement de votre requête », puis « Un problème est survenu lors de l'ajout de ce produit à votre compte Steam. » Aucune raison donnée.
- Refusé deux fois : par la 0.1.9, puis à la main dans la fenêtre de l'application. L'automatisation n'est pas en cause.
- La même page, ouverte sans compte ni produit, met son erreur dans `#error_box .error`, en français comme en anglais. Le connecteur lit cette structure, sans citer le texte. La forme d'une réussite reste inconnue ; seule la possession la prouve.
- L'auteur ne possédait aucun des trois jeux de base. `222621` et `4680240` ont été acceptés, `5557680` non. Même avis « nécessite le jeu de base », même infobulle (« Jusqu'à épuisement du stock »), mêmes champs dans `GetItems`, aucune condition dans `packagedetails` : **rien de public n'annonce le refus**. Cause inconnue, peut-être une règle propre au lot.
- Après `222621`, *Train Simulator Classic* est aussi apparu dans la bibliothèque, sans licence au nom de l'auteur.
- Conséquence : ne jamais prédire un refus ni écarter un DLC d'avance. Un seul essai, puis lire la réponse.
- L'API publique donne le jeu de base (`appdetails`, champ `fullgame`).

## Bandes-annonces (2026-12-28)

Étude seule, rien n'est développé. Requêtes en HTTP simple, sans compte ni cookie.

**Recommandation :** lire dans la fiche la bande-annonce Steam, au clic, avec une simple balise `<video>` et sans bibliothèque. Pour GOG, proposer seulement « Voir sur YouTube » dans le navigateur. Pour Epic, ne rien afficher pour l'instant.

### Ce que donnent les boutiques

| | Steam | GOG | Epic |
|---|---|---|---|
| Source | `appdetails`, déjà lue : ajouter `movies` à `filters` | `api.gog.com/v2/games/<id>`, déjà lue | catalogue, déjà lu, plus deux requêtes |
| Champ | `movies[].hls_h264`, `dash_h264`, `dash_av1` | `_embedded.videos[]` : `provider`, `videoId` | `keyImages[]` de type `heroCarouselVideo` |
| Format | HLS et DASH, H.264 ou AV1, son compris | YouTube seulement | WebM VP8, MP4 H.264, HLS ; image et son séparés |
| Tailles | 360p à 1080p (720p au plus pour une vidéo ancienne) | celles de YouTube | 480p, 720p, 1080p |
| Aperçu | `movies[].thumbnail`, 600 × 337 ou 293 × 165 | `img.youtube.com` | paramètre `cover` de l'adresse, sur `cdn1.epicgames.com` |
| Domaine vidéo | `video.akamai.steamstatic.com` | `www.youtube.com` | `media-cdn.epicgames.com` |

- **Steam, extrait :** `GetItems` avec `include_trailers` donne aussi un `microtrailer` de 6 s, muet, 480p, en WebM ou MP4 (2,4 et 2,0 Mo sur celui mesuré).
- **Steam, anciens fichiers `movie480.mp4` :** présents pour une vidéo ancienne, 404 pour une récente. Ne pas s'en servir.
- **Epic, ancienne forme** `com.epicgames.video://<id>` : `Video.fetchVideoByLocale(videoId, locale)` donne des `mediaRefId`, puis `Media.getMediaRef(mediaRefId)` les adresses.
- **Epic, nouvelle forme** `com.epicgames.video.qs://<id>` : ces requêtes échouent (erreurs 500 et 400) et aucune adresse publique n'a été trouvée. Un des serveurs essayés répond 403 : on s'arrête là.

### Poids des vidéos Steam, son non compris

| Vidéo | Durée | 1080p | 720p | 480p | 360p |
|---|---|---|---|---|---|
| *Train Simulator Classic* | 30 s | 21 Mo | 9,5 Mo | 5,1 Mo | 3,7 Mo |
| *Tagah Character Pack* | 99 s | 72 Mo | 33 Mo | 18 Mo | 13 Mo |
| *The Holiday Express* | 82 s | aucune | 27 Mo | 15 Mo | 11 Mo |

Le son ajoute 0,7 à 2,4 Mo. Pour comparer, une vidéo Epic de 20 s pèse 1,5 Mo (480p), 3 Mo (720p) ou 6 Mo (1080p) en WebM, sans le son.

### Lecture dans WebView2

Essai dans un vrai WebView2 159 (`wry`, fenêtre invisible, son coupé), avec `default-src 'none'` et `media-src` seul.

| Source | `<video>` seule |
|---|---|
| Steam HLS | oui, en 1080p avec le son. Environ 7 Mo chargés pour 4 s lues : le lecteur prend de l'avance |
| Steam `microtrailer` | oui, muet |
| Steam DASH | non, il faudrait une bibliothèque |
| Epic HLS | non, malgré la lecture native. Cause non établie |
| Epic WebM | oui, mais sans le son, livré dans un autre fichier. Le réunir demanderait du code (Media Source Extensions) |
| GOG | non, lecteur YouTube obligatoire |

- `preload="none"` : la vidéo reste inactive jusqu'au clic. L'image d'aperçu, elle, se charge avec la fiche.
- La lecture HLS native date de Chromium 142, selon la presse et non une note officielle. WebView2 se met à jour seul ; sur un poste figé à une version antérieure, la vidéo ne se lirait pas : prévoir de masquer le bouton après une erreur, ou d'ouvrir la page Steam.
- Pas de réglage simple de la qualité : le lecteur choisit. Les listes par taille de Steam n'ont pas le son.

### Offres du moment (12, sans l'emplacement « Mystery Game »)

| Boutique | Offres | Vidéo annoncée | Lisible au clic, avec le son |
|---|---|---|---|
| Epic | 8 | 6 | 0 (2 lisibles sans le son, 4 sans adresse trouvée) |
| GOG | 1 | 0 | 0 |
| Steam | 3 DLC | 2 | 2 |

Jeux connus : 7 sur 7 ont une vidéo chez Steam, 7 sur 7 chez GOG. L'apport viendra donc surtout de Steam ; pour les offres Epic, les plus nombreuses, il est nul aujourd'hui.

### Sécurité et vie privée

- **CSP pour Steam :** ajouter `media-src https://*.steamstatic.com`. Ni `connect-src` ni `frame-src`. L'image d'aperçu passe déjà par `img-src`. Seul `video.akamai` a été observé ; l'astérisque suit la règle des images.
- **Vie privée pour Steam :** aucun cookie déposé pendant l'essai. Steam voit l'adresse IP, comme pour les captures déjà affichées.
- **YouTube intégré, avant tout clic :** environ 1,3 Mo et neuf domaines, dont `doubleclick.net`, et cinq cookies, dont quatre gardés 180 jours.
- **`youtube-nocookie.com`, avant tout clic :** aucun cookie ni `doubleclick.net`, mais autant de poids et sept domaines, dont `www.google.com`. Après lecture : non mesuré.
- **Conclusion :** on peut s'en passer. Garder `frame-src` fermé et ouvrir `https://www.youtube.com/watch?v=<videoId>` dans le navigateur, après avoir vérifié `provider: youtube` et la forme de l'identifiant. Ne pas afficher l'aperçu de `img.youtube.com`, qui contacterait Google dès l'ouverture de la fiche.
