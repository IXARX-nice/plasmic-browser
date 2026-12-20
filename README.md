# Plazm Browser

Navigateur web de tous les jours pour **Windows** (`setup.exe`) et, à terme,
**Linux** (Flatpak), inspiré de Safari : rapide au démarrage, économe en RAM, sans
télémétrie, avec les fonctionnalités qu'on utilise réellement. Logo : une **boule
plasma**.

> **Statut : Phase 1 - premier produit fonctionnel (v0.2.2, 2026-12-20).**
> Le spike Phase 0 a validé l'architecture multi-webviews sur Windows (GO
> conditionnel, voir `docs/SPIKE-RESULTS.md`). Le produit vit dans `src-tauri/` et
> se compile avec Rust seul, sans Node.js. Dépôt :
> `https://github.com/IXARX-nice/plasmic-browser` (slug GitHub historique ; le
> renommer en `plazm-browser` depuis les réglages GitHub redirigera
> automatiquement).

## Fonctionnalités (v0.2.2)

- **Interface Material 3 / Google Workspace** (ADR-016) : chrome en top app bar
  (onglets pilule, omnibox pilule, pastille de sécurité, avatar), panneaux en
  feuilles arrondies, snackbar sombre, assistant de démarrage en carte 560 px
  avec barre d'étape, page « Nouvel onglet » en cartes blanches ; les 15 thèmes
  et le mode privé sont conservés.
- **Onglets** : une webview native par onglet, création/fermeture/activation,
  réouverture du dernier onglet fermé (Ctrl+Shift+T), cycle Ctrl+Tab, Ctrl+1..9.
- **Barre d'adresse intelligente** : URL ou recherche (8 moteurs : DuckDuckGo,
  Google, Bing, Startpage, Brave, Qwant, Ecosia, Yandex), suggestions issues des
  favoris puis de l'historique, navigation clavier (↑/↓/Entrée).
- **Premier démarrage** : assistant animé en 3 étapes (« Merci d'avoir choisi
  Plazm Browser »), choix de la langue, du thème et des préférences.
- **15 thèmes** : Système, Clair, Sombre, Midnight, Ocean, Forest, Sunset, Rosé,
  Nord, Dracula, Sepia, Mono, Neon, Sakura, Coffee.
- **11 langues** : English, Français, Русский, Italiano, Español, Deutsch,
  Português, Polski, Türkçe, 中文, 日本語 (toute l'interface : chrome, panneaux,
  toasts, erreurs, infobulles et page nouvel onglet ; cette dernière suit la langue
  de l'application et se met à jour à chaud).
- **Historique et favoris** persistés localement (profil JSON atomique),
  consultation, suppression, étoile dans la barre d'adresse.
- **Maximisation corrigée** : toutes les webviews sont repositionnées sur
  `Resized` et `ScaleFactorChanged` (y compris à 125 % DPI).
- **Raccourcis clavier** depuis le chrome et depuis n'importe quelle page :
  Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+L, Ctrl+R, Ctrl+Tab, Ctrl+1..9, Ctrl+D,
  Ctrl+Shift+P, Ctrl+H, Ctrl+Shift+O, Ctrl+, (réglages), Ctrl+=/−/0 (zoom),
  F11 (plein écran), Alt+←/→.
- **Mises à jour OTA signées** : manifeste JSON (`updates/latest.json`) signé
  Ed25519 (clé privée hors dépôt, clé publique embarquée dans l'app), vérification
  de version, téléchargement HTTPS, contrôle SHA-256, installation silencieuse
  NSIS. Vérification automatique consentie à l'onboarding (désactivable).
- **Onglets enrichis** : favicons réels (récupérés côté Rust, cache local, data URI),
  réordonnancement par glisser-déposer, affichage icône + titre / icône seule /
  titre seule.
- **Liens externes** (`target="_blank"`, `window.open`) : nouvel onglet **adjacent**
  à l'onglet courant (style Safari), sans fermer la page d'origine.
- **Téléchargements** : popup superposée avec anneau rouge de progression et
  acceptation explicite (« Accepter / Refuser ») avant toute écriture disque,
  option « Télécharger sans demander », règles par domaine ou extension, noms de
  fichiers assainis, anti-collisions, panneau Téléchargements (Ctrl+J).
- **Page « Nouvel onglet » personnalisable** : widgets en grille libre (recherche,
  horloge, raccourcis, notes, météo opt-in, citation) déplaçables et
  redimensionnables, disposition persistée, ou URL personnalisée. Raccourcis
  modifiables (ajout, édition, suppression ; Google avec son logo par défaut) et
  option « Ajouter ce site aux raccourcis » dans le menu ⋯ (overlay sur la page).
- **Suggestions de recherche en direct** dans le nouvel onglet (toujours au premier
  plan) et la barre d'adresse (désactivables, jamais journalisées).
- **Plein écran réel** (F11) : le chrome est masqué et le contenu occupe tout
  l'écran ; Échap ou F11 pour en sortir.
- **Permissions par site** (caméra, micro, notifications, géolocalisation,
  presse-papiers, USB) : demande explicite, mémorisation, page de gestion dans les
  réglages, indicateur dans la barre d'outils.
- **Interface Material 3 / Google Workspace** : onglets et barre d'adresse en
  pilules, pastille de sécurité, panneaux en feuilles arrondies, snackbar sombre,
  animations douces et `prefers-reduced-motion` (désactivable dans les réglages).
- **Sécurité** : schémas d'URL autorisés (http, https, file, about, tauri),
  aucune télémétrie, sortie de secours si le lancement échoue.

## Captures

Interface Material 3 / Google Workspace (thème clair, français).

| Assistant de premier démarrage (français par défaut) | Choix parmi 15 thèmes |
|---|---|
| ![Onboarding](docs/onboarding.png) | ![Thèmes](docs/themes.png) |

| Fenêtre avec barre d'outils et page « Nouvel onglet » | Page « Nouvel onglet » (cartes et widgets) |
|---|---|
| ![Fenêtre](docs/workspace.png) | ![Nouvel onglet](docs/newtab.png) |

| Réglages (apparence, langue, moteur de recherche) | Fenêtre maximisée sur une page |
|---|---|
| ![Réglages](docs/prefs.png) | ![Maximisé](docs/maximized.png) |

## Architecture

- Une fenêtre, une webview **chrome** locale en haut (`src-tauri/dist/index.html`),
  une webview de **contenu** par onglet (jamais réutilisée).
- Le chrome est la seule webview à charger du local ; les pages distantes n'ont
  aucun accès IPC (Tauri refuse l'IPC distant).
- Toute création de webview passe par une commande `async` (invariant WebView2).
- La géométrie est calculée en Rust (`relayout()`), jamais par le DOM.
- Le menu ⋯, les réglages, les téléchargements et leur acceptation utilisent une
  fenêtre popup native superposée : la page reste visible. Les autres panneaux et
  les suggestions conservent le chrome étendu.
- Tauri `=2.13.0` épinglé, API `unstable` isolée dans `src-tauri/src/main.rs`.

## Prérequis de développement

| Outil | État sur la machine de test |
|---|---|
| Rust 1.99.1 + cargo | ✅ installé |
| VS Build Tools 2022 (MSVC, SDK Windows) | ✅ installé |
| WebView2 Runtime 158.x | ✅ installé |
| CLI Tauri 2.13.0 (`cargo install tauri-cli --version "=2.13.0"`) | ✅ installée (nécessaire pour l'installateur) |
| Git 2.56 | ✅ installé |
| Node.js / npm | ❌ non requis pour la Phase 1 (ADR-012) |
| Linux : `flatpak` + `flatpak-builder`, SDK GNOME 51 | à venir (Phase 4) |

## Compiler et lancer

```powershell
cd src-tauri
cargo run --release
```

Vérifications :

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Installateur Windows

```powershell
cd src-tauri
cargo tauri build --bundles nsis
# -> target/release/bundle/nsis/Plazm Browser_0.1.0_x64-setup.exe
```

- Installation par utilisateur (`%LOCALAPPDATA%`), désinstalleur dans
  « Applications et fonctionnalités ».
- WebView2 : `downloadBootstrapper` (téléchargé s'il est absent).
- **Non signé** : SmartScreen affiche « Éditeur inconnu ». Ne pas distribuer
  hors du projet tant que la signature Authenticode n'est pas en place (R8).

## Mises à jour OTA (manifeste signé)

Le dépôt est public, mais **seul le détenteur de la clé privée Ed25519** peut
publier une mise à jour acceptée par l'application. La clé publique est
embarquée dans le binaire (`UPDATE_PUBLIC_KEY_HEX` dans
`src-tauri/src/ota.rs`) ; la clé privée reste **hors du dépôt**, par défaut dans
`%USERPROFILE%\.plazm\update-signing-key.pk8` (ignorée par `.gitignore`).

1. Le manifeste public est `updates/latest.json` sur la branche `main` :
   ```json
   {
     "version": "0.2.2",
     "pubDate": "2026-12-20",
     "notes": "Nouveautés…",
     "windows": {
       "url": "https://github.com/IXARX-nice/plasmic-browser/releases/download/v0.2.2/PlazmBrowser-0.2.2-setup.exe",
       "sha256": "<64 caractères hexadécimaux>",
       "size": 12345678
     },
     "signature": "<128 caractères hexadécimaux : signature Ed25519>"
   }
   ```
2. À chaque release : builder l'installeur, calculer son SHA-256
   (`Get-FileHash`) et sa taille, mettre à jour `updates/latest.json`, puis
   **signer** le manifeste avec la clé privée locale :
   ```powershell
   cd src-tauri
   cargo run --offline --example sign_manifest -- sign "$env:USERPROFILE\.plazm\update-signing-key.pk8" ..\updates\latest.json --write
   ```
   La signature couvre `version`, `pubDate`, `notes` et `windows.{url,sha256,size}`
   (`signing_payload` dans `ota.rs`). Toute modification d'un de ces champs
   invalide la signature.
3. L'application vérifie la signature **avant** toute comparaison de version :
   un manifeste non signé, modifié ou signé par une autre clé est refusé. Elle
   compare ensuite `version` à sa version installée, télécharge l'artefact,
   vérifie son SHA-256 puis lance l'installeur en silencieux (`/S`) avant de
   quitter.
4. Génération d'une nouvelle paire de clés (à faire une seule fois, puis
   reporter la clé publique dans `UPDATE_PUBLIC_KEY_HEX` et rebuilder) :
   ```powershell
   cargo run --offline --example sign_manifest -- keygen "$env:USERPROFILE\.plazm\update-signing-key.pk8"
   ```
   Sauvegarder la clé privée en lieu sûr : sans elle, plus aucune mise à jour
   n'est possible (il faudrait alors rebuilder avec une nouvelle clé publique).

Voir `docs/DECISIONS.md` (ADR-013) pour les limites de sécurité actuelles.

## Données locales

Profil dans `%APPDATA%\com.ixarx.plazmbrowser\profile\` :
`settings.json`, `history.json`, `bookmarks.json`. Cache OTA dans
`%LOCALAPPDATA%\com.ixarx.plazmbrowser\cache\updates\`.

## Documents

| Fichier | Rôle |
|---|---|
| `AGENTS.md` | Contrat de travail, invariants, pièges connus, journal |
| `docs/PLAN.md` | Plan produit et technique : architecture, phases, budgets, risques |
| `docs/RESEARCH.md` | Recherche web sourcée et constats du spike |
| `docs/DECISIONS.md` | Journal des décisions d'architecture (ADR-001 à ADR-014) |
| `docs/SPIKE-RESULTS.md` | Résultats mesurés de la Phase 0 et verdict GO/NO-GO |

## Ce que le projet ne promet pas (encore)

- Pas de moteur maison : le rendu est celui de WebView2 (Windows) / WebKitGTK (Linux).
- Pas de support complet du Chrome Web Store, ni de DRM garanti, ni de synchro cloud.
- Pas encore de SQLite/FTS5, de bloqueur de publicités, de téléchargements, de
  suspension d'onglets, de mode privé, ni de version Linux fonctionnelle.
- Pas encore de signature de code : installeur et OTA non signés.
