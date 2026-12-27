<img src="docs/design/icone/razzia-texte-1024.png" alt="razzia : un raton laveur endormi sur sa manette" width="220">

# razzia

Application Windows 11 légère (Rust, Tauri 2) qui repère les jeux payants devenus temporairement gratuits **à conserver** sur Epic Games, GOG et Steam, et les ajoute à votre compte.

> **État : en développement.** Rien n'est encore utilisable. Suivi dans [docs/STATUS.md](docs/STATUS.md).

## Principes

- Aucun achat, jamais. En cas de doute sur le prix, l'ajout est abandonné.
- L'application ne demande, ne lit et ne stocke aucun mot de passe ni code 2FA : la connexion se fait sur la vraie page de la boutique.
- Aucun contournement de captcha ou de protection anti-bot : l'application s'arrête et vous passe la main.

Données de recoupement : [GamerPower.com](https://www.gamerpower.com/).
