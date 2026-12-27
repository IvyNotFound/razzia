# Réponses enregistrées

Relevées le 2026-12-27 vers 18:33 UTC, sans compte ni cookie, puis réduites aux champs utiles.
Aucune donnée de session. Les valeurs conservées n'ont pas été modifiées ; le balisage de la
recherche Steam est simplifié.

| Fichier | Source |
|---|---|
| `epic_feed.json` | flux Epic : un jeu en cours, un « Mystery Game » à venir |
| `gog_page.json`, `gog_giveaway.json` | sections de l'accueil GOG et section du cadeau |
| `steam_search.json` | recherche Steam : *Train Simulator Classic* à -80 % et trois DLC à -100 % |
| `steam_app_24010.json` | jeu payant renvoyé à tort par la recherche |
| `steam_app_222621.json` | DLC à -100 % |
| `steam_app_440.json` | free-to-play permanent |
| `gamerpower.json` | jeux, DLC, bêta, clé, mobile et entrée périmée |

Aucun jeu Steam à conserver, aucun week-end gratuit et aucune semaine Epic ordinaire n'étaient
en ligne ce jour-là. Ces cas sont construits dans `src/tests.rs` en modifiant une réponse réelle.
