# Règles communes à toutes les lanes

razzia est une application Windows 11 en Rust (Tauri 2, interface Vue 3 + TypeScript). Elle vit dans la zone de notification, repère les jeux payants devenus gratuits **à conserver** sur Epic, GOG et Steam, et les ajoute au compte de l'utilisateur. Lis aussi `docs/STATUS.md` et `docs/sources.md`.

## Règles non négociables

**Argent**
- Aucun achat, jamais. Seul `FreeProof::verify` conclut qu'un jeu est gratuit. Au moindre doute : abandon et échec consigné.
- Ne jamais saisir, lire ni enregistrer un moyen de paiement.

**Comptes**
- L'utilisateur se connecte lui-même sur la vraie page de la boutique. L'application ne demande, ne lit et ne stocke ni mot de passe ni code 2FA.
- Cookies, jetons, noms de compte et données de session n'apparaissent jamais dans les logs, tests, captures ou git. **Le dépôt est public.**
- Aucun ajout réel pendant le développement. `CLICK_POLICY` est ouverte dans la version livrée : tes essais utilisent les faux connecteurs ou un garde qui refuse, jamais un compte réel.
- N'ouvre pas et ne copie pas `%LOCALAPPDATA%\razzia-proto` : ce sont les sessions réelles de l'auteur.

**Captchas et anti-bot**
- Aucun contournement : pas de résolution automatique, de navigateur furtif, de fausse empreinte ni de proxy. Captcha, 2FA ou session expirée : arrêt propre et état « action requise ».

**Sources et licences**
- Ne pas utiliser SteamDB. `vogler/free-games-claimer` et `free-games-claimer-remaster` sont sous AGPL-3.0 : aucune ligne reprise.

**Sécurité**
- Les pages des boutiques n'ont aucun accès à l'IPC de Tauri. Navigation limitée à une liste de domaines par boutique.
- Une seule tentative d'ajout à la fois, recul progressif sur erreur, jamais de boucle de nouvelles tentatives.

## Fonctionnement

- Travaille dans ton worktree et sur ta branche. N'écris que dans les fichiers que ton brief te donne.
- `crates/contracts`, `crates/fakes`, `Cargo.toml` (racine), `docs/` et `prototype/` appartiennent au leader. Besoin d'un changement de contrat ou d'une dépendance : décris-le précisément au leader et continue sur le reste. Un ajout dans le `Cargo.toml` de ton propre crate, à partir des dépendances déjà déclarées à la racine, est libre.
- Petits commits, messages en français. Pousse ta branche ; n'ouvre pas de PR et ne fusionne pas : le leader relit et intègre.
- Bloqué après deux tentatives sérieuses : remonte le problème au lieu d'insister.
- **Aucune fenêtre visible sur l'écran de l'utilisateur** sans son accord, demandé juste avant. Tests cachés, ou réservés à la CI.
- PowerShell : écris un `.ps1` puis exécute-le, jamais de commande en ligne contenant des variables `$`. Pas de WSL. N'arrête que les processus que tu as lancés.
- Dépendances limitées et justifiées. Pas de code spéculatif.

## Vérifications avant de rendre

```
cargo fmt --all --check
cargo clippy -p <ton crate> --all-targets -- -D warnings
cargo test -p <ton crate>
```

Ton rapport final contient : ce qui est fait, les preuves (commandes et résultats), ce qui n'est **pas** vérifié, les risques, et le nom de ta branche.

## CI

La CI ne tourne que sur `main` et `release`. Sur une branche de lane : tests en local, puis un seul `gh workflow run ci.yml --ref <branche>` si le changement ne se vérifie que là-bas. Fusionner `release` avant de pousser, pour ne pas garder l'ancien déclencheur. Supprimer sa branche distante une fois fusionnée.
