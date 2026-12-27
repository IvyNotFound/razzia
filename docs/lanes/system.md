# Lane system

**Objectif :** une application qui se fait oublier : cachée au démarrage, légère, facile à installer et à retirer.

**Fichiers :** `src-tauri/**`, `.github/**`, `scripts/**`.

**Contrats :** implémente `Shell`, expose chaque méthode d'`AppApi` sauf `signal` en commande Tauri du même nom, émet l'événement `snapshot`. En attendant `razzia-core`, branche `razzia_fakes::FakeApi` derrière `Arc<dyn AppApi>` : le remplacement doit tenir en une ligne.

## À livrer

1. **Cycle de vie** : aucune fenêtre au démarrage de Windows (argument `--hidden`) ; un lancement manuel ouvre la fenêtre. Fermer la fenêtre la **détruit** ; plus aucun processus WebView2 au repos. Instance unique : une seconde exécution ouvre la fenêtre.
2. **Zone de notification** : ouvrir, vérifier maintenant, mettre en pause, quitter. L'icône change quand une action est requise. Icônes propres à toutes les tailles, clair et sombre.
3. **Isolation** : les commandes n'acceptent que la fenêtre locale `main`. Déclare le manifeste ACL de l'application et une capacité limitée à cette fenêtre, sans `remote`. Écris un test ou un script qui prouve qu'une page distante ne peut rien appeler. CSP stricte.
4. **Notifications Windows** : une groupée pour les jeux acquis, une par action requise ; un clic ouvre la bonne page. Textes courts, en français.
5. **Signaux** : sortie de veille, perte et retour du réseau, arrêt de session Windows, sans polling.
6. **Démarrage avec Windows** par utilisateur, sans droits administrateur, réversible depuis les réglages.
7. **Journaux** dans `%LOCALAPPDATA%`, taille bornée, sans URL complète ni donnée de session.
8. **Installateur NSIS** par utilisateur, moins de 15 Mo. La désinstallation propose d'effacer les sessions et la base, retire le démarrage automatique et ne laisse rien d'autre.
9. **CI GitHub Actions** (Windows) : format, clippy sans avertissement, tests, vérification et build de `ui/` s'il contient un `package.json`, contrôle que `ui/src/contract` est à jour, recherche de secrets. Actions épinglées par SHA, permissions minimales.
10. **Budgets** : `scripts/budgets.ps1` mesure le build release. Point de départ : `prototype/mesure.ps1`.

| Mesure | Cible | Prototype |
|---|---|---|
| Mémoire au repos, fenêtre fermée | < 30 Mo, zéro processus WebView2 | 4 Mo privés, 27 Mo de working set |
| CPU au repos | ~0 % | 0 ms sur 60 s |
| Ouverture de la fenêtre | < 500 ms | 278 ms (page vide) |
| Installateur | < 15 Mo | non mesuré |

## Critères d'acceptation

Mesures réelles du build release dans le rapport, sans assouplir une cible en silence. N'installe rien sur la machine de l'utilisateur et n'écris pas dans son démarrage automatique sans son accord : teste l'installateur et l'autostart seulement après le lui avoir demandé dans ta session.
