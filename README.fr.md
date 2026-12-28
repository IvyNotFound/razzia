<p align="center">
  <img src="docs/design/icone/razzia-1024.png" alt="razzia : un raton laveur endormi sur sa manette" width="180">
</p>

<h1 align="center">razzia</h1>

<p align="center">
  Ne ratez plus un jeu gratuit. razzia dort près de l'horloge et récupère les jeux payants<br>
  pendant qu'ils sont <b>gratuits à conserver</b> sur Epic Games et GOG.
</p>

<p align="center"><a href="README.md">English</a></p>

## Ce qu'il fait

1. **Il cherche** les jeux payants devenus gratuits à conserver. Ni démos, ni DLC, ni week-ends gratuits, ni free-to-play.
2. **Il vérifie** que le total de la commande est exactement 0. Au moindre doute, il s'arrête.
3. **Il ajoute** le jeu à votre compte, puis le retrouve dans votre bibliothèque.
4. **Il vous prévient**, seulement quand il y a quelque chose à dire.

| Boutique | Trouve les jeux | Les ajoute |
|---|---|---|
| Epic Games | Oui | Automatiquement |
| GOG | Oui | Automatiquement |
| Steam | Oui | À vous de le faire : Steam interdit l'automatisation |

## Prudent par principe

- **Il n'achète jamais rien**, et ne lit ni ne saisit aucun moyen de paiement.
- **Il ne voit jamais votre mot de passe.** Vous vous connectez sur la vraie page de la boutique. La session reste sur votre PC.
- **Il ne contourne aucun captcha.** Il s'arrête et vous passe la main.
- **Un seul clic final par offre**, même après un plantage.

## Léger

Mesuré en CI, fenêtre fermée : environ 3 Mo de mémoire, aucun processus de navigateur, aucun CPU. L'installateur fait moins de 4 Mo.

## Installation

Windows 11, sans droits administrateur. Aucune version n'est encore publiée : [compilez-la](#compiler).

L'application n'est pas signée, Windows peut donc afficher un avertissement. La désinstallation propose d'effacer vos sessions et vos données.

## Bon à savoir

- **Conditions des boutiques.** Elles peuvent restreindre l'automatisation, et vous utilisez razzia à vos risques. Steam l'interdit explicitement : razzia se contente donc d'y signaler les jeux.
- **Ce que razzia confirme pour vous.** Sur Epic, en mode automatique : que vous avez plus de 18 ans, le contrat de licence et la renonciation au droit de rétractation, seulement à 0 €. Sur GOG, réclamer un cadeau vous abonne au marketing ; razzia vous en désabonne aussitôt.
- **Pays.** Les offres et les prix sont lus pour la France, en euros. Les autres pays n'ont pas été testés.
- **Un doute ? Choisissez « Notification seule »** pour chaque boutique dans les Réglages.

## Compiler

Il faut Rust, Node.js et les outils de compilation C++ de Visual Studio.

```powershell
./scripts/installateur.ps1
```

L'installateur est écrit dans `target/release/bundle/nsis/`.

## Quand une boutique change sa page

razzia refuse plutôt que de deviner : un changement se voit donc par un jeu « non ajouté ». Le journal, dans `%LOCALAPPDATA%\io.github.ivynotfound.razzia\journaux`, donne le motif, sans aucun contenu de page.

- Adresses et sélecteurs : un fichier par boutique dans [`crates/stores/src`](crates/stores/src).
- Sources des offres : [`crates/discovery/src`](crates/discovery/src).
- Ce à quoi ressemblaient les vraies pages : [`docs/sources.md`](docs/sources.md).
- Diagnostiquer une commande Epic sans cliquer : [`releve-epic.js`](crates/stores/examples/releve-epic.js).

L'état du projet et les décisions sont dans [`docs/STATUS.md`](docs/STATUS.md).

## Crédits

Recoupement des offres par [GamerPower.com](https://www.gamerpower.com/). Mascotte générée avec FLUX 3 Image Klein. razzia n'est affilié ni à Epic Games, ni à GOG, ni à Valve.

## Licence

[MIT](LICENSE). Un outil de fan, gratuit. Les noms et logos des boutiques appartiennent à leurs propriétaires et ne sont pas couverts par cette licence.
