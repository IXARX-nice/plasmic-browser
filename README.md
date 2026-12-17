# Plazm Browser

Navigateur web de tous les jours pour **Windows** (`setup.exe`) et, à terme,
**Linux** (Flatpak), inspiré de Safari : rapide au démarrage, économe en RAM, sans
télémétrie, avec les fonctionnalités qu'on utilise réellement. Logo : une **boule
plasma**.

> **Statut : Phase 1 — premier produit fonctionnel (v0.1.0, 2026-12-16).**
> Le spike Phase 0 a validé l'architecture multi-webviews sur Windows (GO
> conditionnel, voir `docs/SPIKE-RESULTS.md`). Le produit vit dans `src-tauri/` et
> se compile avec Rust seul, sans Node.js. Dépôt :
> `https://github.com/IXARX-nice/plasmic-browser` (slug GitHub historique ; le
> renommer en `plazm-browser` depuis les réglages GitHub redirigera
> automatiquement).

## Fonctionnalités (v0.1.0)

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
  Português, Polski, Türkçe, 中文, 日本語 (toute l'interface, y compris la page
  nouvel onglet).
- **Historique et favoris** persistés localement (profil JSON atomique),
  consultation, suppression, étoile dans la barre d'adresse.
- **Maximisation corrigée** : toutes les webviews sont repositionnées sur
  `Resized` et `ScaleFactorChanged` (y compris à 125 % DPI).
- **Raccourcis clavier** depuis le chrome et depuis n'importe quelle page :
  Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+L, Ctrl+R, Ctrl+Tab, Ctrl+1..9, Ctrl+D,
  Ctrl+Shift+P, Ctrl+H, Ctrl+Shift+O, Ctrl+, (réglages), Ctrl+=/−/0 (zoom),
  F11 (plein écran), Alt+←/→.
- **Mises à jour OTA** : manifeste JSON (`updates/latest.json`), vérification de
  version, téléchargement HTTPS, contrôle SHA-256, installation silencieuse NSIS.
  Vérification automatique consentie à l'onboarding (désactivable).
- **Page nouvel onglet** locale : recherche web et raccourcis.
- **Sécurité** : schémas d'URL autorisés (http, https, file, about, tauri),
  aucune télémétrie, sortie de secours si le lancement échoue.

## Captures

| Assistant de premier démarrage (français par défaut) | Choix parmi 15 thèmes |
|---|---|
| ![Onboarding](docs/onboarding.png) | ![Thèmes](docs/themes.png) |

| Page « Nouvel onglet » | Fenêtre maximisée (thème Sombre, français) |
|---|---|
| ![Nouvel onglet](docs/newtab.png) | ![Maximisé](docs/maximized.png) |

## Architecture

- Une fenêtre, une webview **chrome** locale en haut (`src-tauri/dist/index.html`),
  une webview de **contenu** par onglet (jamais réutilisée).
- Le chrome est la seule webview à charger du local ; les pages distantes n'ont
  aucun accès IPC (Tauri refuse l'IPC distant).
- Toute création de webview passe par une commande `async` (invariant WebView2).
- La géométrie est calculée en Rust (`relayout()`), jamais par le DOM.
- Les panneaux (menu, historique, favoris, réglages, mises à jour, à propos) et
  les suggestions s'affichent dans le chrome étendu à toute la fenêtre, le contenu
  étant masqué le temps du panneau.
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

## Mises à jour OTA

1. Le manifeste public est `updates/latest.json` sur la branche `main` :
   ```json
   {
     "version": "0.2.0",
     "pubDate": "2027-01-15",
     "notes": "Nouveautés…",
     "windows": {
       "url": "https://github.com/IXARX-nice/plasmic-browser/releases/download/v0.2.0/PlazmBrowser-0.2.0-setup.exe",
       "sha256": "<64 caractères hexadécimaux>",
       "size": 12345678
     }
   }
   ```
2. À chaque release, publier l'installeur dans GitHub Releases, calculer son
   SHA-256 (`Get-FileHash`) et mettre à jour `updates/latest.json`.
   La release **v0.1.0** est publiée avec l'asset
   `PlazmBrowser-0.1.0-setup.exe` (SHA-256 `50987dcf…61e2b`, 2 316 482 octets).
3. L'application compare `version` à sa version installée, télécharge l'artefact
   si elle est plus récente, vérifie le SHA-256 puis lance l'installeur en
   silencieux (`/S`) avant de quitter.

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
