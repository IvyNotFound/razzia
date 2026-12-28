# Lane stores

**Objectif :** les vrais connecteurs. Sessions, ajout et preuve de possession, dans cet ordre : GOG, Epic. **Steam** : ajout automatique demandé le 2026-12-28, désactivé par défaut (voir `docs/STATUS.md`).

**Fichiers :** `crates/stores/**`. **Contrats :** le trait `Store` (`store.rs`), `FreeProof` et `is_epic_withdrawal_waiver` (`proof.rs`). Les parcours réels sont décrits dans `docs/sources.md` et observables dans `prototype/` (à lire, pas à recopier tel quel).

## À livrer

1. **Socle commun** : une webview par opération, détruite avant tout retour, erreurs et délais compris. Profil persistant par boutique et par compte, sous un dossier reçu en paramètre. Liste de domaines par boutique, domaines d'authentification compris ; pages de panier et de paiement GOG bloquées. Aucune capacité IPC. Remplissage automatique désactivé. URL et sélecteurs de chaque boutique dans son seul module.
2. **Sessions** : aucune fenêtre visible sans clic de l'utilisateur ; seuls `login` et `open_for_user` en affichent une, tout le reste est caché. `login` visible, l'utilisateur saisit tout. `session` ne confond jamais « déconnecté » et « page illisible ». `logout` efface réellement le profil sur le disque. Google refusé dans la webview : erreur claire.
3. **Ajout** : lire la preuve, `authorize_final_click`, puis cliquer au plus une fois et rendre la main **juste après** : c'est `core` qui relit `owns`. Le permis est consommé par la fonction qui clique, et par elle seule.
   - GOG : `save_recovery` avec l'état des abonnements avant l'ajout ; `settle` ne décoche que ce que l'ajout a coché, puis relit. Possession visible après environ une minute.
   - Steam : total lu sur la page, `subid` du formulaire égal à `claim_ref`.
   - Epic : pages en `/fr/`. `inspect` donne prix d'origine, fin, jaquette et `claim_ref`. Vérifier le texte `eu.waiver.*` avant le clic, puis n'accepter que la fenêtre reconnue. Autre texte : `AcceptTerms`. Produit gratuit en permanence, DLC : `NotFreeToKeep`.
4. **Anti-bot** : captcha ou 2FA visible : `StoreError::Action`, rien d'autre.
5. **`open_for_user`** : ouvre la page utile dans la session et rend la main à la fermeture.

## Critères d'acceptation

La logique qui interprète une page est séparée de la webview et testée sur des échantillons réduits, sans donnée personnelle. Obligatoires, par boutique : total différent de 0, total illisible, offre expirée, déjà possédé, session expirée, captcha, réseau coupé, page modifiée, mauvais jeu affiché, refus du garde (aucun clic). Webview détruite dans chaque chemin.

Essais réels : **lecture et simulation seulement**, `DRY_RUN` restant à `true`, avec un exemple `--example essai` et un dossier de profils neuf. Demande à l'utilisateur de s'y connecter lui-même dans ta session. N'utilise pas les profils du prototype.
