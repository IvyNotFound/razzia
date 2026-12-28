# État du projet

Mis à jour le 2026-12-27.

**Phase : verrou levé, version 0.1.2. Reste : premier clic GOG de l'application au prochain cadeau, redémarrage du PC, README final.** Étape 0 validée par l'auteur, contrats figés dans `crates/contracts`.

## Reprendre le projet comme leader

Le leader découpe, relit et intègre ; il possède `crates/contracts`, `crates/fakes`, le `Cargo.toml` racine et `docs/`. Une sous-session, une branche et un worktree par lane. Il relance lui-même les vérifications avant chaque fusion, prévient les lanes avant de changer un contrat, et parle français à l'auteur, franchement et sans remplissage.

| Lane | Brief | Vague | État |
|---|---|---|---|
| core | [core.md](lanes/core.md) | 1 | **terminée et fusionnée** |
| discovery | [discovery.md](lanes/discovery.md) | 1 | **terminée et fusionnée** |
| ui | [ui.md](lanes/ui.md) | 1 | **terminée et fusionnée** |
| system | [system.md](lanes/system.md) | 1 | **terminée et fusionnée** |
| stores | [stores.md](lanes/stores.md) | 2 : GOG, puis Steam, puis Epic | **fusionnée**, dernières corrections avant de lever le verrou |
| review | brief dans la session | avant fusion de stores et avant livraison | deux relectures faites ; une dernière avant de lever le verrou |

**Solliciter l'auteur seulement pour :** la direction visuelle, le premier ajout réel de chaque boutique (avec lui devant l'écran), et toute remise en cause des règles non négociables.

**Terminé quand :** l'installateur fonctionne, démarre caché avec Windows et se désinstalle proprement ; les sessions survivent à un redémarrage du PC ; chaque boutique tient son mode avec au moins un ajout réel prouvé (sinon le dire) ; les budgets sont mesurés en release ; la relecture finale ne laisse rien d'ouvert sur l'argent, les secrets ou l'isolation ; le README explique l'installation, les limites et la réparation d'un connecteur.

## Fait

- Environnement vérifié : Rust 1.100, MSVC Build Tools 2022, WebView2 159, Node 26, Tauri 2.13.1.
- Endpoints testés sans compte : voir [sources.md](sources.md).
- Prototype WebView2 écrit dans `prototype/` (jetable), compilé en release.
- Premier ajout réel GOG : commande à 0, jeu possédé, marketing retiré automatiquement. Leçons dans [sources.md](sources.md), transmises à la lane core.

## Verdict validé

| Boutique | Verdict | Réserve |
|---|---|---|
| Epic | automatique, **ajout réel prouvé** (*The Seven Enchantments*, 2026-12-27) | aucun captcha sur cet essai, mais possible : bascule alors en « action requise » |
| GOG | automatique, **ajout réel prouvé** (*Memoria*, 2026-12-27) | |
| Steam | automatique possible, notification seule conseillée | les conditions de Steam interdisent l'automatisation |

## Mesures (build release du prototype)

| Mesure | Cible | Résultat |
|---|---|---|
| Mémoire au repos, webviews détruites | < 30 Mo | 3,6 à 4,1 Mo privés, 25 à 27 Mo de working set |
| Processus WebView2 au repos | 0 | 0 (19 avec les trois boutiques ouvertes, 786 Mo) |
| CPU au repos | ~0 % | 0 ms sur 60 s |
| Ouverture de la fenêtre | < 500 ms | 278 ms à froid, 235 ms ensuite (page vide) |

## Non vérifié

Ajout réel d'un jeu Steam (seul un DLC a été essayé), session après redémarrage du PC, connexion via Google, conditions d'Epic et de GOG.

## Décisions

| Date | Décision |
|---|---|
| 2026-12-27 | Nom définitif : razzia |
| 2026-12-27 | Dépôt GitHub **public** (et non privé), sans aucun secret ni donnée de session |
| 2026-12-27 | Repli GOG si la connexion WebView2 échoue : jeton collé par l’auteur dans l’application, chiffré localement. Jamais pour passer outre un anti-bot |
| 2026-12-27 | GOG : retirer automatiquement le consentement marketing après l'ajout, et prouver la gratuité sans total |
| 2026-12-27 | Verdict validé : Epic et GOG automatiques, Steam en notification seule par défaut |
| 2026-12-27 | GOG : la preuve « annonce et bandeau concordants » remplace le total à 0, illisible sur cette boutique |
| 2026-12-27 | Epic : accepter automatiquement la renonciation au droit de rétractation, si le total est à 0 et le texte reconnu mot pour mot |
| 2026-12-27 | Direction visuelle B, accent vert `#62d2a8` |
| 2026-12-27 | Icône : raton laveur sans contour, endormi sur sa manette, fond vert et écharpe corail ; 23 poses dans `docs/design/mascotte` |
| 2026-12-27 | Steam : détection et notification seulement pour l'instant, ajout automatique reporté |
| 2026-12-28 | Epic : au clic final, razzia confirme pour l'auteur qu'il a plus de 18 ans et accepte le CLUF, si la mention est exactement celle relevée |
| 2026-12-28 | Verrou levé pour Epic et GOG, après l'ajout automatique de *Bunnyhop* |
| 2026-12-28 | Interface en 32 langues ; Epic et GOG restent lus en français et en anglais en arrière-plan |
| 2026-12-28 | Barre de titre verte dessinée par l'application ; décor « petite île », un lieu par menu ; le raton bouge d'un seul bloc |
| 2026-12-28 | Humble Bundle : lecture de la page Bibliothèque du site (l'ancienne API interne répond 404), pour le compte de l'auteur, informé que Humble interdit les outils automatiques. Prototype en lecture seule d'abord ; désactivé par défaut, révélation seulement sur clic |
| 2026-12-28 | Licence MIT |
| 2026-12-28 | Le nom affiché s'écrit « Razzia ». Identifiant, dossiers, exécutable et dépôt gardent `razzia` |
| 2026-12-28 | Mise à jour intégrée prouvée en CI, de la 0.1.9 à une version suivante. À refaire avec la vraie chaîne : 1.0.0 publiée, puis 1.0.1 identique |
| 2026-12-28 | **1.0.0 puis 1.0.1 publiées.** Vraie mise à jour réussie chez l'auteur en 3,4 s, comptes et réglages gardés |
| 2026-12-28 | Publication en une commande, lancée par l'auteur : `publier.ps1 -Publier`, mot de passe dans le presse-papiers. Clé et mot de passe jamais sur GitHub |
| 2026-12-28 | Contrôle à chaque démarrage et au réveil, en plus de la fréquence choisie. CI seulement sur `main` et `release` |
| 2026-12-28 | Steam : ajout automatique voulu par l'utilisateur, informé de la section 4.C. « Me prévenir » reste le défaut, avertissement à l'activation. Premier ajout réel avec lui, sur un DLC offert jusqu'au 4 janvier 19 h |
| 2026-12-28 | Option « Inclure les DLC », Steam seulement, désactivée par défaut, proposée dans le tuto et indépendante du mode : signalés avec « Me prévenir », ajoutés avec « Ajouter automatiquement » |
| 2026-12-28 | Première release publique sur GitHub sans Humble, qui reste sur la branche `humble` |
| 2026-12-28 | Premier ajout réel sur Steam réussi avec l'utilisateur (*The Holiday Express*), l'ajout automatique entre dans la release |
| 2026-12-28 | Mise à jour intégrée depuis les releases GitHub, signée, installée seulement après un clic ; obligatoire dans la première release. Clé privée sur le PC de l'auteur, jamais dans le dépôt ni la CI |
| 2026-12-28 | Vérifié par l'utilisateur : « Ouvrir » lance GOG Galaxy sur un jeu possédé (*Memoria*). Restent Epic, Steam et un jeu GOG non possédé |
| 2026-12-27 | Commits faits avec l'adresse noreply de GitHub |

## Choix de conception

- Un seul endroit conclut « gratuit » : `FreeProof::verify`. Un seul délivre un clic final : le garde de `core`, après écriture en base.
- La base interdit deux tentatives ouvertes et deux clics finals pour la même offre et le même cycle (`crates/contracts/schema/001_init.sql`).
- Fenêtre au lancement : jamais au démarrage de Windows (argument `--hidden`), toujours sur un lancement manuel.
- Interface : routage par hash, `#/accueil`, `#/historique`, `#/comptes`, `#/reglages`. CSP sans `'unsafe-inline'`. Liens externes en `<a href>` : l'enveloppe n'ouvre que GamerPower.com.
- `system` appelle Windows par la caisse `windows` plutôt que par trois plugins Tauri ; tout `unsafe` reste dans un seul module.
- `CLICK_POLICY` (`crates/contracts/src/policy.rs`) vaut `Tous` depuis le 2026-12-28, avec l'accord de l'auteur. `RAZZIA_ESSAI=<offre>` à la compilation la restreint à un seul clic sur une offre ; jamais dans une version livrée.
- Les types TypeScript et les états d'écran fictifs sont générés par `cargo test -p razzia-contracts -p razzia-fakes`.

## Règles non négociables

- Aucun achat, aucun moyen de paiement lu ou saisi. Total illisible ou différent de 0 : abandon.
- Aucun mot de passe, code 2FA, cookie ou jeton dans les logs, tests, captures ou git.
- Aucun ajout réel sans accord explicite ; le premier de chaque boutique se fait avec l'auteur.
- Aucun contournement de captcha ou d'anti-bot.
- Les pages des boutiques n'ont pas accès à l'IPC de Tauri.

## Après la v1

- **Humble Bundle** (abonnement mensuel), décidé par l'auteur le 2026-12-27. Rien n'est testé : commencer par un prototype.
  1. Semi-automatique : prévenir, montrer les jeux non récupérés, ouvrir la page d'activation avec la clé prête à coller.
  2. Automatique ensuite, boutique par boutique (Steam, GOG, Blizzard), si les tests sont bons.
  - Ne jamais toucher à l'abonnement, au paiement ni à la pause d'un mois. Ne pas révéler la clé d'un jeu déjà possédé. Clés chiffrées localement, jamais dans les journaux ni git.
- **Steam** : ajout automatique livré dans `release`, prouvé le 2026-12-28 sur le DLC 222621.
- **Epic** : lire dans la session le catalogue filtré à -100 %, pour ne plus dépendre de GamerPower.
