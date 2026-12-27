# Lane core

**Objectif :** le cycle des offres, la base, le planificateur et les réglages. C'est ici que se joue « jamais deux ajouts, jamais un achat ».

**Fichiers :** `crates/core/**`.

**Contrats :** implémente `AppApi` (`api.rs`), fournis `ClaimGuard` (`store.rs`), consomme `Store`, `Discovery` et `Shell`. Applique `SCHEMA_V1`.

## À livrer

1. **Base** : ouverture, migration par `PRAGMA user_version`, `foreign_keys`, WAL. Base illisible ou plus récente que l'application : `ApiError::Storage`, sans jamais écraser le fichier.
2. **Moteur** : `Engine::new(...)` avec horloge injectable, puis une boucle pilotée par événements. Aucun polling au repos : dormir jusqu'à la prochaine échéance ou un signal.
3. **Cycle** : toute transition passe par `OfferState::can_become`. Pour chaque offre en cours : `Discovery::confirm`, puis `Store::inspect` si `NeedsStorePage`, `Store::owns`, puis selon `StoreMode` : ajout, notification ou rien. `Off` : la boutique n'est pas contactée.
4. **Tentative** : le garde refuse si `DRY_RUN`, vérifie `FreeProof::verify`, écrit `proof_json` et `click_committed_at` dans une transaction validée, puis seulement délivre le permis. Si l'écriture échoue : `Refusal::NotRecorded`. Après le clic : `owns` avec quelques relectures espacées, puis `settle`. Possession non prouvée : `action_required` / `check_possession`. `settle` en échec : jeu acquis, et action `marketing_opt_out` signalée.
5. **Reprise après crash** : au démarrage, une tentative ouverte **avec** `click_committed_at` n'est jamais recliquée : relire `owns`, rejouer `settle`, conclure. **Sans** clic : clore la tentative et repartir de `confirmed`.
6. **Planification** : premier contrôle peu après le démarrage une fois le réseau disponible, puis selon le réglage, à l'heure de début des offres annoncées, et rattrapage sur `Resumed`. Recul progressif avec plafond sur erreur ; une offre en échec n'est retentée qu'au contrôle suivant, trois fois au plus. Calculs en UTC.
7. **Notifications** via `Shell` : une seule groupée pour les jeux acquis, une immédiate par action requise, jamais deux fois la même.
8. **Réglages, pause, historique** avec total économisé par devise. `logout` et `login` mettent `account` à jour.

## Critères d'acceptation

Tests sans réseau ni attente réelle (`tokio::time::pause`, `razzia-fakes`), avec `FakeStore::final_clicks()` comme juge de paix. Obligatoires : total différent de 0 ; total illisible ; offre expirée pendant l'ajout ; déjà possédé ; session expirée ; captcha ; réseau coupé avant puis après le clic ; clic réussi mais jeu absent ; crash à chaque étape de la tentative (rouvrir la base et relancer un moteur) ; deux contrôles simultanés ; offre expirée puis revenue ; mystery game jamais ajouté ; sortie de veille ; mode `Notify` et `Off` ; `DRY_RUN` ne clique jamais. Pour tester le chemin réel, rends le verrou injectable dans `Engine`, avec `DRY_RUN` pour valeur de production.
