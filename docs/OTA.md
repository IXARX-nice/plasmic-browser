# Publication d'une OTA — procédure pour les IA et mainteneurs

Depuis la mise en place de la **signature automatique en CI**, aucune IA ni
personne n'a besoin de manipuler la clé privée pour publier une mise à jour.
La clé privée Ed25519 est stockée uniquement dans le secret GitHub Actions
`OTA_SIGNING_KEY_B64` (chiffré côté GitHub), en plus d'une sauvegarde hors ligne.

## Procédure complète (sans clé)

1. **Bumper la version** dans les trois fichiers (mêmes valeurs) :
   - `src-tauri/Cargo.toml` : `version = "X.Y.Z"`
   - `src-tauri/tauri.conf.json` : `"version": "X.Y.Z",`
   - `src-tauri/Cargo.lock` : bloc `[[package]] name = "plazm-browser"` → `version = "X.Y.Z"`
2. **Notes de version (optionnel)** : créer `updates/notes-X.Y.Z.txt`
   (UTF-8, une ou quelques lignes). Sinon le workflow utilise les notes passées
   en entrée `notes` de `workflow_dispatch`, sinon `Plazm Browser X.Y.Z`.
3. **Vérifier localement** (depuis `src-tauri`) :
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --offline --all-targets -- -D warnings
   cargo test --offline
   ```
4. **Committer, taguer et pousser** :
   ```powershell
   git add -A
   git commit -m "chore(release): bump vX.Y.Z"
   git tag vX.Y.Z
   git push origin main
   git push origin vX.Y.Z
   ```
   Le tag `vX.Y.Z` déclenche le workflow **Release Windows (NSIS)**.
5. **C'est tout.** Le workflow GitHub Actions :
   - construit l'installateur NSIS ;
   - le publie dans la Release `vX.Y.Z` sous
     `PlazmBrowser-X.Y.Z-setup.exe` (+ `.sha256`) ;
   - écrit `updates/latest.json` avec la version, les notes, la date, l'URL,
     la taille et le SHA-256 exacts de l'asset CI ;
   - signe le manifeste avec la clé privée du secret `OTA_SIGNING_KEY_B64` et
     vérifie la signature avec la clé publique embarquée ;
   - commit et pousse `updates/latest.json` sur `main`.

Pour reconstruire une release existante sans nouveau tag :
`Actions` → `Release Windows (NSIS)` → `Run workflow` avec le tag (ex. `v0.3.1`)
et éventuellement les notes.

## Ce que l'IA ne doit jamais faire

- Ne pas committer de clé privée, de token GitHub ou de fichier contenant un
  secret dans le dépôt.
- Ne pas publier un `updates/latest.json` signé à la main en parallèle du
  workflow (le workflow le remplace et le re-signe).
- Ne pas utiliser un installateur compilé localement pour le manifeste : le
  hash doit être celui de l'asset construit par la CI.

## Configuration unique du secret (côté GitHub)

`Settings` → `Secrets and variables` → `Actions` → `New repository secret` :

- **Name** : `OTA_SIGNING_KEY_B64`
- **Value** : la clé privée PKCS#8 (83 octets) encodée en base64 (112 caractères),
  telle qu'elle figure dans la sauvegarde confidentielle hors ligne.

La clé publique correspondante est embarquée dans
`src-tauri/src/ota.rs` (`UPDATE_PUBLIC_KEY_HEX`) :
`ec0e89effa36f8bf3efce7f870d514567babecad3e62eadb9064ce451be384cb`.
Ne la changer qu'en régénérant toute la chaîne de mise à jour.

## Dépannage

- **« Secret OTA_SIGNING_KEY_B64 manquant »** : ajouter le secret ci-dessus.
- **Signature invalide** : le secret ne correspond pas à la clé publique, ou le
  manifeste a été modifié après signature. Corriger le secret et relancer le
  workflow.
- **Échec des tests** (`cargo fmt`, `clippy`, `cargo test`, tests i18n) : la CI
  s'arrête avant de construire l'installateur.
