# Lane ui

**Objectif :** une interface sombre, rapide et élégante. Un outil soigné, pas un tableau de bord générique ni un launcher de plus.

**Fichiers :** `ui/**`, sauf `ui/src/contract/**`, généré depuis Rust.

**Contrats :** `ui/src/contract/contract.ts` pour les types. Commandes Tauri = méthodes d'`AppApi` (`crates/contracts/src/api.rs`), en `snake_case` ; événement unique `snapshot`. États d'écran fictifs dans `ui/src/contract/fixtures/*.json` : fige l'horloge sur leur champ `now`.

## Étape 1 : deux directions visuelles, puis ARRÊT

Fais deux maquettes navigables de l'**accueil** seulement, vraiment différentes (composition, typographie, densité, couleur d'accent), avec les données `active` et `action_required`. Montre-les à l'utilisateur en captures à 900×640 et 2560×1300, donne ton avis en une phrase chacune, puis **attends son choix**. N'écris aucun autre écran avant.

## Étape 2 : tous les écrans

- **Accueil** : l'état en une phrase (« Tout est à jour, prochain contrôle à 18:00 »), puis ce qui demande une action, puis les offres en cours (jaquette, boutique, temps restant, état), puis les offres à venir.
- **Historique** : jeux récupérés, date, boutique, total économisé.
- **Comptes** : trois boutiques, connecter ou déconnecter. La déconnexion efface réellement le profil : le dire avant de confirmer.
- **Réglages** : démarrage avec Windows, fréquence, notifications, et par boutique : automatique, notification seule ou désactivée. « À propos » avec un lien actif vers GamerPower.com, qui l'exige.
- **Premier lancement** : d'abord un écran d'accueil avec le raton (`docs/design/icone/razzia-texte-1024.png`), qui explique razzia en deux phrases. Aucune boutique ne s'ouvre sans un clic sur son bouton « Se connecter », et « Plus tard » est toujours possible. Ensuite : connexion des trois boutiques, chacune facultative. Pour Steam, une phrase dit que l'automatisation est interdite par ses conditions, puis l'utilisateur choisit le mode (notification seule par défaut). Pour GOG, une phrase dit que réclamer un cadeau abonne au marketing et que razzia s'en désabonne aussitôt. Pour Epic, une phrase dit que razzia accepte à la place de l'utilisateur la renonciation au droit de rétractation, seulement sur les jeux à 0 €.
- **Simulation** : si `dry_run` est vrai, le dire clairement.

## Exigences

- Vue 3, TypeScript strict, Vite. Pas de bibliothèque de composants, pas de police téléchargée au démarrage.
- Fond sombre neutre, **une** couleur d'accent, contraste AA. Ni dégradé violet, ni effet de verre partout, ni emoji en guise d'icônes.
- Navigation complète au clavier, focus visible, rôles et libellés corrects. Animations courtes, coupées par `prefers-reduced-motion`.
- L'écran de l'utilisateur fait 5120×1440 : belle en petit (900×640) comme en large, sans étirer les lignes de texte.
- États vides, chargement et erreur tous dessinés. Chaque `ActionReason`, `FailureReason` et `ApiError` a un texte français qui dit ce qui s'est passé et quoi faire ; un `switch` exhaustif le garantit à la compilation.
- Dates affichées en heure locale. Jaquette absente ou en erreur : repli dessiné. Titre externe : jamais de `v-html`.
- Routage par hash : `#/accueil`, `#/historique`, `#/comptes`, `#/reglages`. Un clic sur une notification change `location.hash`, fenêtre ouverte ou non.
- CSP sans `'unsafe-inline'` : pas d'attribut `style=""` statique, les liaisons `:style` de Vue passent. Liens externes en `<a href>` normal ; l'enveloppe n'ouvre que GamerPower.com.
- Premier affichage rapide : un seul bundle léger, aucun travail avant le premier rendu.

## Critères d'acceptation

`npm run check` (types), `npm run test` et `npm run build` passent. Captures réelles de chaque écran dans chaque état, en petit et en large, regardées une par une. L'interface tourne dans un navigateur sans Tauri, sur les données fictives, avec un sélecteur d'état visible seulement en développement.
