# État du projet

Mis à jour le 2026-12-27.

**Phase : étape 0 (faisabilité), en cours.** Les lanes ne démarrent qu'après l'accord de l'auteur sur le verdict par boutique.

## Fait

- Environnement vérifié : Rust 1.100, MSVC Build Tools 2022, WebView2 159, Node 26, Tauri 2.13.1.
- Endpoints testés sans compte : voir [sources.md](sources.md).
- Prototype WebView2 écrit dans `prototype/` (jetable), compilé en release.

## Reste à faire dans l'étape 0

1. Prototype jetable : connexion, session conservée après redémarrage, lecture de la possession, simulation jusqu'au dernier bouton.
2. Mémoire mesurée avec toutes les webviews détruites.
3. Connexions faites par l'auteur, puis verdict : automatique, assisté ou impossible.

## Décisions

| Date | Décision |
|---|---|
| 2026-12-27 | Nom définitif : razzia |
| 2026-12-27 | Dépôt GitHub **public** (et non privé), sans aucun secret ni donnée de session |
| 2026-12-27 | Repli GOG si la connexion WebView2 échoue : jeton collé par l’auteur dans l’application, chiffré localement. Jamais pour passer outre un anti-bot |
| 2026-12-27 | Commits faits avec l'adresse noreply de GitHub |

## Questions ouvertes pour l'auteur

- GOG n'affiche aucun total à 0 (prix catalogue toujours payant pendant le cadeau) : quelle preuve équivalente accepter ?
- GOG : réclamer un cadeau vaut consentement marketing (confirmé). Quel comportement choisir ?

## Règles non négociables

- Aucun achat, aucun moyen de paiement lu ou saisi. Total illisible ou différent de 0 : abandon.
- Aucun mot de passe, code 2FA, cookie ou jeton dans les logs, tests, captures ou git.
- Aucun ajout réel sans accord explicite ; le premier de chaque boutique se fait avec l'auteur.
- Aucun contournement de captcha ou d'anti-bot.
- Les pages des boutiques n'ont pas accès à l'IPC de Tauri.
