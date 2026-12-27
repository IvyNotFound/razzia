# État du projet

Mis à jour le 2026-12-27.

**Phase : étape 0 terminée, verdict soumis à l'auteur.** Les contrats et les lanes ne démarrent qu'après son accord.

## Fait

- Environnement vérifié : Rust 1.100, MSVC Build Tools 2022, WebView2 159, Node 26, Tauri 2.13.1.
- Endpoints testés sans compte : voir [sources.md](sources.md).
- Prototype WebView2 écrit dans `prototype/` (jetable), compilé en release.

## Verdict proposé

| Boutique | Verdict | Réserve |
|---|---|---|
| Epic | automatique | captcha possible au clic final : bascule alors en « action requise » |
| GOG | automatique | preuve de gratuité et retrait du marketing à confirmer au premier ajout |
| Steam | automatique possible, notification seule conseillée | les conditions de Steam interdisent l'automatisation |

## Mesures (build release du prototype)

| Mesure | Cible | Résultat |
|---|---|---|
| Mémoire au repos, webviews détruites | < 30 Mo | 3,6 à 4,1 Mo privés, 25 à 27 Mo de working set |
| Processus WebView2 au repos | 0 | 0 (19 avec les trois boutiques ouvertes, 786 Mo) |
| CPU au repos | ~0 % | 0 ms sur 60 s |
| Ouverture de la fenêtre | < 500 ms | 278 ms à froid, 235 ms ensuite (page vide) |

## Non vérifié

Ajout réel, captcha Epic au clic, session après redémarrage du PC, connexion via Google, conditions d'Epic et de GOG.

## Décisions

| Date | Décision |
|---|---|
| 2026-12-27 | Nom définitif : razzia |
| 2026-12-27 | Dépôt GitHub **public** (et non privé), sans aucun secret ni donnée de session |
| 2026-12-27 | Repli GOG si la connexion WebView2 échoue : jeton collé par l’auteur dans l’application, chiffré localement. Jamais pour passer outre un anti-bot |
| 2026-12-27 | GOG : retirer automatiquement le consentement marketing après l'ajout, et prouver la gratuité sans total |
| 2026-12-27 | Commits faits avec l'adresse noreply de GitHub |

## Questions ouvertes pour l'auteur

- GOG n'affiche aucun total à 0 : accepter la preuve décrite dans [sources.md](sources.md) à la place ?
- Steam : mode par défaut ?

## Règles non négociables

- Aucun achat, aucun moyen de paiement lu ou saisi. Total illisible ou différent de 0 : abandon.
- Aucun mot de passe, code 2FA, cookie ou jeton dans les logs, tests, captures ou git.
- Aucun ajout réel sans accord explicite ; le premier de chaque boutique se fait avec l'auteur.
- Aucun contournement de captcha ou d'anti-bot.
- Les pages des boutiques n'ont pas accès à l'IPC de Tauri.
