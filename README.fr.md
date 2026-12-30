<p align="center">
  <img src="docs/design/icon/razzia-1024.png" alt="Razzia : un raton laveur endormi sur sa manette" width="180">
</p>

<h1 align="center">Razzia</h1>

<p align="center">
  Ne ratez plus un jeu gratuit. Razzia dort près de l'horloge et récupère les jeux payants<br>
  pendant qu'ils sont <b>gratuits à conserver</b> sur Epic Games, GOG et Steam.
</p>

<p align="center"><a href="https://github.com/IvyNotFound/razzia/releases/latest"><b>Télécharger pour Windows 11</b></a> · <a href="README.md">English</a></p>

<p align="center"><img src="docs/captures/accueil-fr.png" alt="Accueil : les jeux offerts en ce moment, avec des filtres par boutique et par genre" width="800"></p>

## Ce qu'il fait

1. **Il cherche** les jeux payants devenus gratuits à conserver. Ni démos, ni week-ends gratuits, ni free-to-play.
2. **Il vérifie** que le total est exactement 0. Au moindre doute, il s'arrête.
3. **Il ajoute** le jeu à votre compte, puis le retrouve dans votre bibliothèque.
4. **Il vous prévient**, seulement quand il y a quelque chose à dire.

| Boutique | Au départ | Ajout automatique |
|---|---|---|
| Epic Games | Ajoute les jeux | Oui |
| GOG | Ajoute les jeux | Oui |
| Steam | Vous prévient seulement | Au choix, [à vos risques](#bon-à-savoir). Les DLC gratuits aussi, si vous voulez |

Vous avez aussi une fiche par jeu avec ses captures et, quand la boutique en a une, sa bande-annonce ; votre historique et vos économies ; des filtres par boutique et par genre ; et un bouton qui ouvre le jeu dans Steam, Epic Games ou GOG Galaxy.

<p align="center"><img src="docs/captures/fiche-fr.png" alt="Fiche d'un jeu" width="400"> <img src="docs/captures/historique-fr.png" alt="Historique" width="400"></p>

## Si léger qu'on peut le laisser tourner

Fenêtre fermée, donc presque tout le temps, Razzia utilise moins de **10 Mo de mémoire** et presque pas de processeur : 0,2 ms sur 30 secondes. Laissez-le se lancer avec Windows et oubliez-le.

L'affichage passe par WebView2, déjà présent dans Windows 11, et seulement quand la fenêtre est ouverte (environ 150 Mo sur le PC de l'auteur) ou pendant l'ajout d'un jeu. L'installateur fait moins de 5 Mo. Des tests automatiques refusent toute version qui dépasse les limites de mémoire, de processeur ou de taille.

## Prudent par principe

- **Il n'achète jamais rien**, et ne lit ni ne saisit aucun moyen de paiement.
- **Il ne voit jamais votre mot de passe.** Vous vous connectez sur la vraie page de la boutique. La session reste sur votre PC.
- **Il ne contourne aucun captcha.** Il s'arrête et vous passe la main.
- **Un seul clic final par offre**, même après un plantage.
- **Ni compte, ni pistage.** Razzia ne contacte que les boutiques, GamerPower et GitHub. Une bande-annonce GOG est une vidéo YouTube, chargée seulement si vous la lancez. [Vie privée](PRIVACY.md).

## Installation

Windows 11, sans droits administrateur. [Téléchargez la dernière version](https://github.com/IvyNotFound/razzia/releases/latest), ouvrez-la et suivez le petit tutoriel.

L'application n'est pas signée par un certificat Windows, qui peut donc afficher un avertissement. La désinstallation propose d'effacer vos sessions et vos données.

**Mises à jour.** Razzia cherche une nouvelle version sur GitHub au démarrage, puis une fois par jour. Celle trouvée au démarrage s'installe toute seule, dès que Razzia n'a rien d'autre à faire ; celle trouvée plus tard attend votre clic. Chaque mise à jour porte la signature de l'auteur, et Razzia refuse toute autre. Les Réglages permettent de couper l'installation automatique, ou la recherche elle-même.

## Langues

32 langues, selon celle de Windows, et l'anglais pour toutes les autres. La plupart des traductions n'ont pas été relues par un natif : vos corrections sont les bienvenues.

## Bon à savoir

- **Conditions des boutiques.** Elles peuvent restreindre l'automatisation, et vous utilisez Razzia à vos risques. **Steam l'interdit explicitement** : l'ajout automatique y est désactivé au départ, et votre compte pourrait être restreint si vous l'activez.
- **Ce que Razzia confirme pour vous.** Sur Epic, en mode automatique : que vous avez plus de 18 ans, le contrat de licence et la renonciation au droit de rétractation, seulement à 0 €. Sur GOG, réclamer un cadeau vous abonne au marketing ; Razzia vous en désabonne aussitôt.
- **Rester connecté à Epic.** Epic ferme souvent la session. S'il demande seulement de confirmer le seul compte qu'il a gardé en mémoire, Razzia clique dessus pour vous, en arrière-plan. Il ne tape jamais de mot de passe.
- **Pays.** Les offres et les prix sont lus pour la France, en euros. Les autres pays n'ont pas été testés.
- **DLC.** Steam refuse parfois un DLC gratuit sans dire pourquoi. Razzia essaie une fois et vous le dit.
- **Un doute ? Choisissez « Notification seule »** pour chaque boutique dans les Réglages.

Un bug ? Utilisez **Signaler un bug** dans les Réglages, ou [ouvrez un ticket](https://github.com/IvyNotFound/razzia/issues/new/choose). N'y mettez jamais de mot de passe, de clé ni de page de commande.

## Politique de signature

Les versions ne portent pas encore de certificat Windows. Razzia a déposé une demande auprès de la SignPath Foundation ; si elle est acceptée, ceci s'appliquera : Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Développement, relecture et approbation : [IvyNotFound](https://github.com/IvyNotFound). Chaque version est approuvée à la main.
- Vie privée : voir [PRIVACY.md](PRIVACY.md) (en anglais).

## Compiler

Il faut Rust, Node.js et les outils de compilation C++ de Visual Studio.

```powershell
./scripts/build-installer.ps1
```

L'installateur est écrit dans `target/release/bundle/nsis/`.

## Quand une boutique change sa page

Razzia refuse plutôt que de deviner : un changement se voit donc par un jeu « non ajouté ». Le journal, dans `%LOCALAPPDATA%\io.github.ivynotfound.razzia\logs`, donne le motif, sans aucun contenu de page.

- Adresses et sélecteurs : un fichier par boutique dans [`crates/stores/src`](crates/stores/src).
- Sources des offres : [`crates/discovery/src`](crates/discovery/src).
- Ce à quoi ressemblaient les vraies pages : [`docs/sources.md`](docs/sources.md).
- Diagnostiquer une commande Epic sans cliquer : [`probe-epic.js`](crates/stores/examples/probe-epic.js).

Les règles et l'organisation du code sont dans [CONTRIBUTING.md](CONTRIBUTING.md), les décisions dans [docs/STATUS.md](docs/STATUS.md) (en anglais).

## Crédits

Recoupement des offres par [GamerPower.com](https://www.gamerpower.com/). Mascotte générée avec FLUX 3 Image Klein. Razzia n'est affilié ni à Epic Games, ni à GOG, ni à Valve.

## Licence

[MIT](LICENSE). Un outil de fan, gratuit. Les noms et logos des boutiques appartiennent à leurs propriétaires et ne sont pas couverts par cette licence.
