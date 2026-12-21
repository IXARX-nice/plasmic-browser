# Décisions d'architecture (ADR)

Format court : contexte → décision → conséquences. Statuts : `proposé`,
`accepté`, `remplacé`, `rejeté`. Toute décision validée doit être reflétée
dans `AGENTS.md` (invariants) et `docs/PLAN.md`.

---

## ADR-001 — Tauri v2 + webviews natives, validé par le spike

**Statut :** accepté (2026-12-12, GO conditionnel de la Phase 0)

**Contexte.** Il faut un navigateur Windows + Linux, léger, avec un moteur à jour.
Embarquer Chromium (Electron/CEF) coûte 150–250 Mo et des centaines de Mo de RAM.
Les moteurs système sont disponibles partout : WebView2 (Windows 10/11) et
WebKitGTK (Linux).

**Décision.** Construire sur Tauri v2 + wry, avec une fenêtre native, une webview
« chrome » et une webview de contenu par onglet.

**Conséquences.**
- Binaire et installateur légers, moteur mis à jour par l'OS (sécurité).
- Dépendance à l'API `unstable` de Tauri → pin + crate isolé.
- Pas de contrôle total du moteur (process model, flags, extensions).
- Rendu dépendant de la version du runtime installé (support hétérogène).

---

## ADR-002 — Une webview de contenu par onglet

**Statut :** accepté (validé par le spike : 10 onglets, fermeture sans fuite)

**Contexte.** Réutiliser une seule webview et restaurer l'état à chaque bascule
serait plus économe, mais détruit l'état JS, les formulaires, les lecteurs vidéo,
et rend la bascule lente.

**Décision.** Une webview par onglet non suspendu ; les onglets suspendus sont
détruits et restaurés depuis un snapshot.

**Conséquences.**
- Bascule instantanée entre onglets chauds.
- Coût mémoire proportionnel au nombre d'onglets chauds → politique de suspension obligatoire.
- Positionnement/taille à gérer manuellement (pas de layout DOM).

---

## ADR-003 — SQLite (rusqlite, bundled) + FTS5

**Statut :** proposé

**Contexte.** Historique, favoris, sessions, réglages, statistiques de blocage.
Besoin de recherche plein texte rapide et d'écritures transactionnelles.

**Décision.** SQLite embarqué (`rusqlite` feature `bundled`), mode WAL, FTS5 pour
l'historique et les favoris. Une base par profil ; base mémoire pour le privé.

**Conséquences.**
- Zéro dépendance externe, fichier unique, migrations versionnées.
- Taille de binaire +~1,5 Mo (acceptable).
- Attention aux écritures fréquentes : batchs et transactions.

---

## ADR-004 — Bloqueur : adblock-rust, deux backends

**Statut :** proposé

**Contexte.** WebView2 permet d'intercepter les requêtes ; WebKitGTK expose les
content blockers déclaratifs (format Safari). Réimplémenter un moteur de filtres
serait long et fragile.

**Décision.** Une liste de filtres source (EasyList, EasyPrivacy, uBO, listes
régionales) compilée par `adblock-rust` :
- Windows : matching réseau natif via `AddWebResourceRequestedFilterWithRequestSourceKinds` ;
- Linux : conversion `content-blocking` → `WebKitUserContentFilterStore` ;
- cosmétique : injection CSS/JS au `document_start` dans les deux cas.

**Conséquences.**
- Efficacité proche de uBO sur Windows, plus limitée sur Linux (pas de scriptlets).
- Statistiques agrégées côté Rust pour le rapport de confidentialité.
- Mise à jour des listes = recompilation (asynchrone, jamais bloquante).

---

## ADR-005 — Overlays : menus natifs + fenêtres popup

**Statut :** accepté (validé partiellement par le spike Windows, 2026-12-12)

**Contexte.** Les webviews enfants sont des couches natives : un dropdown HTML de
la webview chrome ne peut pas s'afficher au-dessus de la webview de contenu.

**Décision.**
1. Menus et menus contextuels : API native (`muda` via Tauri).
2. Autocomplétion, sélecteur de profil, débordement d'onglets : fenêtre popup
   sans décoration, positionnée sous l'ancre, fermée sur perte de focus.
3. Pas de dropdown HTML débordant dans le chrome.

**Conséquences.**
- UX cohérente avec l'OS, pas de clipping.
- **Validé au spike** : la popup s'affiche au-dessus du contenu, mais
  `always_on_top(true)` à la création ne suffit pas ; il faut réaffirmer le topmost
  après `show()` (`set_always_on_top(true)`) ou pré-créer la fenêtre au démarrage.
- La fermeture au clic extérieur n'est pas automatique (la fenêtre overlay ne reçoit
  pas le blur) : prévoir un hit-test / hook sur l'activation de la fenêtre principale.
- Le focus et le cycle de vie des popups restent à tester sérieusement en Phase 1.
- Le chrome doit exposer les ancres (rectangles) au backend.
- Implémentation Phase 1 : le menu ⋯, les réglages, les téléchargements et leur
  acceptation utilisent la fenêtre native overlay ; le chrome principal reste à
  92 px et la page de contenu reste visible.

---

## ADR-006 — UI : Svelte 5 + TypeScript + Vite, sans framework CSS

**Statut :** proposé

**Contexte.** Le chrome doit démarrer vite, consommer peu, et rester maintenable.
React + une bibliothèque de composants coûterait cher en JS et en RAM.

**Décision.** Svelte 5 (runes), TypeScript strict, Vite, CSS écrit à la main avec
des design tokens. Icônes en sprite SVG inline. Aucune dépendance UI runtime.

**Conséquences.**
- Bundle chrome < 150 Ko gzip (objectif).
- Moins de composants prêts à l'emploi → investissement design initial.
- Pas de SSR (inutile ici).

---

## ADR-007 — Linux : Flatpak sur `org.gnome.Platform//51`, WebKitGTK 4.1

**Statut :** proposé

**Contexte.** Le runtime GNOME 51 fournit WebKitGTK 2.54.1 — **API 6.0 (GTK4) et
API 4.1 (GTK3)** —, GTK 4.24, et les codecs via extension. Tauri 2.13.0/wry 0.58.2
utilisent encore `gtk 0.19` + `webkit2gtk 3.1.0`, donc **GTK3 + WebKitGTK 4.1**.
La migration GTK4/WebKitGTK 6.0 est mergée dans `dev` mais pas dans cette release.

**Décision.** Cibler `org.gnome.Platform//51`, compiler le binaire dans le SDK,
permettre Wayland et X11, permissions minimales, codecs via
`org.freedesktop.Platform.codecs-extra`. Rester sur l'API 4.1 tant que Tauri ne
publie pas la migration GTK4.

**Conséquences.**
- Pas de libadwaita/GTK4 pour la v1 Linux ; UI native limitée, mais Flatpak stable.
- Pas de WebRTC, pas d'EME, pas de WebAuthn mesurés dans ce runtime → limites documentées.
- Téléchargements limités à `xdg-download` (configurable).
- Un seul format de distribution Linux (pas de `.deb` en v1).
- Réévaluer GTK4/WebKitGTK 6.0 à chaque montée de version de Tauri.

---

## ADR-008 — Épingler Tauri et isoler l'API instable

**Statut :** accepté (indépendant du spike)

**Contexte.** `Window::add_child` est derrière la feature `unstable` ; les types
natifs exposés par `with_webview` changent en release mineure. Une mise à jour
automatique peut casser le build ou le comportement.

**Décision.** Version exacte (`=2.x.y`) dans `Cargo.toml`, `Cargo.lock` commité,
feature `unstable` activée uniquement dans `plasmaweb-engine`, revue manuelle de
chaque montée de version, CI qui compile sur les deux OS.

**Conséquences.**
- Pas de correctifs de sécurité automatiques → revue mensuelle planifiée.
- Un seul crate à adapter en cas de rupture d'API.

---

## ADR-009 — Aucune télémétrie, réseau minimal

**Statut :** accepté

**Décision.** Aucune analytics, aucun crash report automatique, aucune requête au
démarrage. Seuls appels réseau : navigation utilisateur, mises à jour de filtres
(opt-out), vérification de mise à jour (opt-out), favicons si activés.

**Conséquences.**
- Moins de surface d'attaque et de bruit réseau.
- Pas de métriques d'usage : les décisions produit reposent sur les tests et les retours.

---

## ADR-010 — Politique de suspension des onglets

**Statut :** proposé

**Décision par défaut.** Suspendre après 15 min d'inactivité si plus de 8 onglets
ouverts. Ne jamais suspendre : onglet visible, onglet épinglé, lecture audio/vidéo
active, formulaire modifié, téléchargement en cours, onglet marqué « garder actif ».

**Conséquences.**
- Gain mémoire mesurable au-delà de 8 onglets.
- Risque de perte d'état JS sur les apps complexes → snapshots + restauration de
  scroll, et possibilité de désactiver la politique.
- Ordre de grandeur mesuré au spike : ~42 Mo privés par onglet actif (site léger,
  WebView2 158). La politique doit viser ≤ 700 Mo privés à 10 onglets.

---

## ADR-011 — La mémoire se mesure en octets privés (Windows) et en PSS (Linux)

**Statut :** accepté (2026-12-12, issu du spike)

**Contexte.** Le plan initial parlait de « RSS » et de « working set ». Le spike a
montré un écart de ~40 % entre working set et octets privés pour exactement le même
état (10 onglets : 968 Mo WS vs 421 Mo privés). Le working set additionne, pour
chaque process de l'arbre WebView2, des pages physiques partagées ; il dépend du
nombre de renderers et non de l'usage réel. Une porte de sortie basée dessus
pénalise artificiellement les architectures multi-process.

**Décision.**
- Métrique de référence : somme des **octets privés** sur l'arbre de process de
  l'application (`measure.ps1`), PSS sous Linux (`smem`).
- Le working set reste mesuré et publié, mais **indicatif** : il sert à la
  comparaison avec les autres navigateurs, jamais à valider une porte.
- Toute mesure est publiée avec : machine, échelle DPI, version de WebView2, nombre
  d'onglets ouverts **et actifs**, état de suspension, commit.
- L'arbre de process se construit **depuis le PID de l'app** ; jamais par nom
  d'image (`SearchHost.exe` et les widgets ont leur propre runtime WebView2).

**Conséquences.**
- `docs/PLAN.md` §7 exprime les cibles en octets privés, avec l'étalon Phase 0.
- Les chiffres publiés seront plus crédibles (et plus flatteurs) que les
  comparaisons officielles en RSS, mais ils sont méthodologiquement justes.
- Un outil de mesure unique doit être maintenu (`bench/`, puis CI) pour éviter les
  comparaisons entre méthodes différentes.

---

## ADR-012 — Chrome en HTML/CSS/JS natif pour la Phase 1 (Svelte différé)

**Statut :** accepté (2026-12-16)

**Contexte.** Le plan prévoyait Svelte 5 + Vite dans `ui/`. La machine de
développement n'a ni Node.js ni npm, et le spike a prouvé qu'un chrome HTML/CSS/JS
servi par `frontendDist` suffit. Le besoin immédiat est un produit installable et
testable (onglets, réglages, onboarding, OTA), pas une chaîne de build front.

**Décision.** Pour la Phase 1, le chrome vit dans `src-tauri/dist/index.html`
(HTML/CSS/JS sans build, sans dépendance runtime) et la page « nouvel onglet »
dans `src-tauri/dist/newtab.html`. `src-tauri` se compile avec `cargo` seul.
Le passage à Svelte 5 reste la cible dès que Node.js est disponible et que le
nombre de vues le justifie ; les commandes IPC et les événements (`tabs:updated`,
`settings:changed`, `chrome:focus`, `update:status`, `panel:changed`) sont le
contrat stable que Svelte consommera sans changement.

**Conséquences.**
- Aucun `npm install` / `npm run check` / vitest pour l'instant : la Definition of
  Done est adaptée (cargo fmt/clippy/test + vérification manuelle).
- Le chrome est chargé localement avec `withGlobalTauri: true` et une CSP explicite
  (`'unsafe-inline'` pour le CSS et le JS du chrome) ; les pages distantes ne
  peuvent pas invoquer les commandes (IPC distant refusé par Tauri).
- Toute donnée distante affichée dans le chrome (titres, URL) est échappée via `esc()`.
- Les tests UI automatisés viendront avec la bascule Svelte/Playwright.

---

## ADR-013 — OTA : manifeste JSON signé Ed25519 sur `main` + SHA-256 + installeur silencieux

**Statut :** accepté (2026-12-16), amendé (2026-12-17) — signature Ed25519 des
manifestes ; amendé (2026-12-21) — signature automatique en CI ; à durcir en
Phase 4 (Authenticode + signature de code)

**Contexte.** Plazm Browser doit se mettre à jour sans magasin d'applications.
Le plugin `tauri-plugin-updater` exige une clé de signature et des artefacts
`createUpdaterArtifacts` ; la CLI de build n'est pas disponible dans tous les
environnements de développement. Un mécanisme simple, testable et indépendant de
la CI est nécessaire maintenant. Le dépôt reste public ; un manifeste vérifié par
SHA-256 seul permettrait à quiconque obtient un accès en écriture au dépôt (ou
un token compromis) de publier une mise à jour arbitraire.

**Décision.**
- Manifeste public `updates/latest.json` sur la branche `main` :
  `{ version, pubDate, notes, windows: { url, sha256, size }, signature }`.
- `src-tauri/src/ota.rs` :
  - `fetch_manifest` lit le manifeste (HTTPS, timeout 12 s) puis **vérifie la
    signature Ed25519** (`verify_manifest`) avant de l'accepter : un manifeste
    non signé, modifié ou signé avec une autre clé est refusé avant toute
    comparaison de version ;
  - la charge utile signée (`signing_payload`) est canonique :
    `plazm-update-v1\nversion\npubDate\nnotes\nurl\nsha256\nsize` (champs vides et
    `0` si `windows` est absent) ;
  - la clé publique (32 octets hex) est embarquée dans `UPDATE_PUBLIC_KEY_HEX`
    (`ec0e89effa36f8bf3efce7f870d514567babecad3e62eadb9064ce451be384cb`) ;
  - la clé privée PKCS#8 est générée et conservée **hors du dépôt**, par défaut
    `%USERPROFILE%\.plazm\update-signing-key.pk8` (`.gitignore` couvre `*.pk8`
    et `update-signing-key*`) ;
  - `src-tauri/examples/sign_manifest.rs` (outil local, hors bundle) :
    `keygen <cle>` génère la paire, `sign <cle> <manifest.json> [--write]` signe
    et auto-vérifie, `verify <cle-publique> <manifest.json>` contrôle ;
  - dépendance directe `ring = "=0.17.14"` (déjà présente via rustls, licence
    ISC, ajoutée sans téléchargement) pour Ed25519 ;
  - comparaison de versions numériques, téléchargement HTTPS uniquement,
    vérification SHA-256 obligatoire (64 caractères hex), écriture dans
    `app_cache_dir()/updates`, puis lancement de l'installeur NSIS `/S` et sortie
    de l'application.
- `update_install` n'accepte qu'un chemin canonicalisé situé sous le dossier de
  cache `updates` (pas d'exécution arbitraire depuis le chrome).
- La vérification automatique (6 s après le démarrage) est une option consentie à
  l'onboarding (`autoUpdate`, activée par défaut, désactivable) : elle constitue
  l'unique appel réseau hors navigation, conformément à ADR-009.
- `updates/latest.json` est signé à chaque release avec l'outil ci-dessus.
  Depuis le 2026-12-21, la signature est **automatisée en CI** : le workflow
  `.github/workflows/release-windows.yml` (job `build-windows`, étape
  « Publish signed OTA manifest ») reconstruit la clé privée depuis le secret
  GitHub Actions chiffré `OTA_SIGNING_KEY_B64`, signe le manifeste avec
  `sign_manifest`, vérifie avec `UPDATE_PUBLIC_KEY_HEX`, puis commit et pousse
  `updates/latest.json` sur `main`. La clé privée reste hors du dépôt ; aucune
  IA n'a besoin de la manipuler pour publier une OTA (voir `docs/OTA.md`).
  Les notes de version proviennent de l'entrée `notes` de `workflow_dispatch`,
  sinon de `updates/notes-<version>.txt`, sinon `Plazm Browser <version>`. La
  release `v0.1.0` (asset `PlazmBrowser-0.1.0-setup.exe`, SHA-256
  `50987dcf7282187686afc511cfafdde25cf8cc7f41a81f7f364a241442861e2b`,
  2 316 482 octets) ne vérifiait pas les signatures ; la release `v0.1.1`
  publie le premier binaire vérificateur et son manifeste signé.

**Conséquences.**
- Un tiers ne peut pas publier de mise à jour acceptée, même s'il peut lire ou
  forker le dépôt, sans la clé privée (ou le secret GitHub Actions
  `OTA_SIGNING_KEY_B64`, réservé aux administrateurs du dépôt).
- Une IA disposant d'un accès en écriture au dépôt peut publier une OTA sans
  jamais voir la clé : bump de version, tag `vX.Y.Z`, push ; la CI construit,
  signe et publie le manifeste. Si le secret `OTA_SIGNING_KEY_B64` manque ou
  ne correspond pas à la clé publique, l'étape OTA échoue avant toute
  publication. Si `main` était modifié par un intrus sans
  la clé, toutes les applications refuseraient le manifeste (déni de mise à jour,
  pas d'exécution arbitraire).
- Perdre la clé privée impose de rebuilder avec une nouvelle clé publique et de
  republier un installateur manuel.
- Pas encore de signature Authenticode de l'installeur ni de signature de code :
  SmartScreen affiche « Éditeur inconnu » et un téléchargement direct reste à
  vérifier par SHA-256. Ne pas distribuer hors du projet tant que R8 (Phase 4)
  n'est pas en place.
- Les mises à jour automatiques ne fonctionnent que sur Windows ; Linux/Flatpak
  passera par le dépôt Flatpak.
- Testé par tests unitaires (`is_newer`, refus des URL non HTTPS, acceptation
  d'un manifeste signé, refus d'un manifeste non signé / falsifié champ par champ
  / signé par une autre clé / signature malformée, validité de la clé publique
  embarquée) et par vérification manuelle du panneau « Mises à jour ».

---

## ADR-014 — Raccourcis clavier des pages distantes via le titre médié par Rust

**Statut :** accepté (2026-12-16)

**Contexte.** Quand une webview de contenu a le focus, le chrome ne reçoit plus les
touches : Ctrl+L, Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+1..9 étaient inutilisables dès
qu'on cliquait dans une page (limite identifiée par le spike). L'invariant 3
interdit l'IPC dans les webviews de contenu.

**Décision.** Un script d'initialisation est injecté dans chaque webview de contenu
(`CONTENT_SCRIPT`). Sur les raccourcis concernés, il écrit temporairement dans
`document.title` la valeur `\u200bPLAZM:<commande>:<horodatage>`, puis restaure le
titre après 160 ms. Rust lit les changements de titre via
`on_document_title_changed` ; un titre commençant par le préfixe n'est jamais
affiché comme titre d'onglet et déclenche `dispatch()` (nouvel onglet, fermer,
rouvrir, onglet suivant/précédent, focus barre d'adresse, zoom, ouvrir un lien).
Pour le focus de la barre d'adresse, Rust émet `chrome:focus` vers le chrome qui
sélectionne l'omnibox. Le clic milieu et Ctrl+clic sur un lien passent par le même
canal (`open:<url>`).

**Conséquences.**
- Les raccourcis fonctionnent depuis n'importe quelle page sans ouvrir d'IPC.
- Le canal est unidirectionnel et sans privilège : une page ne peut que demander
  une action déjà permise à l'utilisateur (ouvrir un onglet, fermer, etc.).
- Si une page réécrit son titre pendant les 160 ms, le titre restauré peut être
  temporairement faux ; le prochain changement de titre le corrige.
- À remplacer par un hook clavier natif quand `plasmaweb-engine` existera.

---

## ADR-015 — Fonctionnalités v0.5 : canal titre étendu, téléchargements et permissions côté Rust

**Statut :** accepté (2026-12-19)

**Contexte.** Le plan v0.5 ajoute favicons réels, liens `target="_blank"` en onglet
adjacent, acceptation explicite des téléchargements, permissions par origine,
suggestions de recherche en direct, nouvel onglet à widgets et refonte visuelle.
Les webviews de contenu restent sans IPC (invariant 3) et le chrome reste local
avec une CSP stricte (`img-src 'self' data:`, ADR-012).

**Décision.**
- **Favicons** : le script de contenu signale l'URL de l'icône via le même canal
  titre que les raccourcis (`fav:<url>`, ADR-014). Rust la télécharge (ureq, 4 s,
  64 Kio max, types image uniquement), la convertit en `data:image/...;base64`,
  la met en cache par hôte dans `favicons.json` (200 entrées max) et l'expose dans
  `TabInfo.favicon`. Le chrome n'affiche que des data URI d'image validées.
- **Liens** : `WebviewBuilder::on_new_window` retourne toujours `Deny` et crée un
  onglet via `core_new_tab_at` (insertion après l'onglet courant si
  `link_open_position == "adjacent"`, sinon en fin de liste). `window.open` ne crée
  jamais de fenêtre système non maîtrisée.
- **Téléchargements** : `on_download` intercepte `Requested` et retourne `false` ;
  rien n'est écrit par le moteur. Rust crée une entrée `pending` puis laisse le
  chrome afficher « Accepter / Refuser » ; l'écriture se fait après acceptation
  (ou automatiquement selon `download_auto_accept`/`download_rules`, une règle
  `deny` l'emportant). Les noms sont assainis, les collisions résolues (` (n)`),
  l'écriture passe par un fichier `.plazm-part` renommé à la fin. La permission
  `AutomaticDownloads` suit le même réglage (anti-rafale).
- **Permissions** : `on_permission_request` consulte `permissions.json` par
  origine (`origin_of` : schéma + hôte + port) et type ; sans règle, Rust émet
  `permission:asked` et retourne `Default` (boîte native WebView2) — jamais
  d'accord silencieux. Commandes `permissions_list`/`permission_set`/`permissions_clear`.
- **Suggestions live** : commande async `live_suggest` (spawn_blocking, ureq,
  timeout 2 s) interrogeant l'endpoint JSON du moteur par défaut, parsée en 8
  suggestions max ; désactivée par `live_suggestions=false` ; jamais journalisée.
- **Nouvel onglet** : `new_tab_mode` = `builtin` (page `newtab.html` à widgets) ou
  `url` (`new_tab_url`). Widgets en grille libre 24 colonnes (déplacement et
  redimensionnement pointeur, aimantation), disposition persistée dans
  `newtab.json` via `newtab_get`/`newtab_set` (et localStorage de secours ; la
  source de vérité reste Rust quand l'IPC est disponible). Météo sur opt-in
  explicite (`weather_fetch`, Open-Meteo, seul le nom de ville est envoyé).
- **Réglages** : nouveaux champs `Settings` avec `#[serde(default)]` pour rester
  rétro-compatible avec les `settings.json` v0.1.x.

**Conséquences.**
- Aucune capability supplémentaire pour les webviews de contenu ; la nouvelle
  page nouvel onglet utilise les mêmes événements/commandes que le chrome (fenêtre
  `main`).
- Les téléchargements sont entièrement maîtrisés par Rust (pas de reprise/pause
  encore ; un téléchargement refusé n'écrit rien).
- Le refus `NewWindowResponse::Deny` + création asynchrone évite le deadlock
  WebView2 (invariant 5).
- WebUSB n'a pas de callback dédié dans Tauri 2.13 : géré comme permission `usb`
  dans les réglages ; le comportement natif WebView2 reste à valider en Phase 2.
- Mica/Acrylique natif (`DWMWA_SYSTEMBACKDROP_TYPE`) n'est pas encore activé ;
  la refonte est purement CSS pour l'instant (`safari_visual_refresh`).
- **v0.2.1** : le plein écran est piloté par l'état Rust `Inner.fullscreen`
  (chrome masqué, contenu en `content_bounds_full`, `F11`/`Échap` relayés par le
  canal titre, `Ctrl+L` restaure le chrome). Les raccourcis du nouvel onglet
  vivent dans `newtab.json` (`shortcuts`, défaut Google unique avec logo SVG
  local) ; le menu ⋯ propose « Ajouter ce site aux raccourcis » via un overlay
  (`shortcut_add` + `favicon_get`, événement `newtab:updated`) sans nouvelle
  surface IPC pour les webviews de contenu.
- **v0.2.2** : l'i18n devient une porte de fusion (`cargo test i18n`) — les
  11 langues doivent exposer exactement les mêmes clés que `en`, et toute clé
  littérale utilisée par `t()`/`tr()` doit exister. La page nouvel onglet suit
  `settings.language` et réagit à `settings:changed` (plus de dépendance à
  `navigator.language` hors premier lancement). Les messages d'erreur du backend
  restent en français/anglais côté Rust et sont mappés dans `errorText()` côté
  chrome pour être affichés dans la langue active.

## ADR-016 — Système de design Material 3 / Google Workspace (2026-12-20)

**Statut.** Accepté, remplace l'inspiration Safari CSS d'ADR-015 comme langage visuel
par défaut (le réglage `safari_visual_refresh` et les 15 thèmes restent honorés).

**Décision.**
- Le chrome (`src-tauri/dist/index.html`) et la page « Nouvel onglet »
  (`src-tauri/dist/newtab.html`) partagent un jeu de jetons : canvas `#F8FAFD`,
  surfaces `#FFFFFF` (rayon 24), tonal `#F0F4F9`, champs `#EDF2FA`, accent
  `#0B57D0` (texte blanc sur primaire), état actif `#D3E3FD`/`#041E49`, texte
  `#1F1F1F` / secondaire `#444746`, séparateur 1 px `#C4C7C5`, statuts vert
  `#146C2E`/`#C4EED0`, ambre `#7A4F01`/`#FEEFC3`, rouge `#B3261E`/`#F9DEDC`.
  Les variantes sombres et les 13 thèmes colorés redéfinissent les mêmes jetons.
- Chrome : hauteur logique conservée à **92 px** (onglets 40 px en pilule, barre
  d'outils 52 px avec marque, omnibox pilule 44 px, pastille de sécurité,
  avatar/accès réglages, boutons ronds, snackbar `#303030` en bas à gauche).
- Surfaces : feuilles et panneaux en rayon 28, listes/suggestions en lignes
  arrondies, chips bordées `#747775`, badges de statut, formulaires *outlined*
  (rayon 8, focus accent), CTA pilule, survol `rgba(31,31,31,.06)` sur 150 ms,
  icônes SVG 16–20 px, `prefers-reduced-motion` respecté.
- Onboarding : carte centrée max 560 px (rayon 28), barre de progression, libellé
  d'étape, textes d'aide et engagement de confidentialité, tous traduits dans
  les 11 langues (`onb.step`, `onb.langHelp`, `onb.searchHelp`, `onb.privacy`).
- Pas de rail de navigation 256 px ni de tableaux dans le produit : les
  exigences correspondantes sont portées par le menu ⋯ (feuille étroite de
  navigation) et les listes de l'historique/favoris/téléchargements.

**Conséquences.**
- Aucune modification de la logique métier, de l'état Rust, des commandes IPC,
  des 15 thèmes ni du mode privé ; les webviews de contenu gardent leurs bounds
  (`CHROME_H = 92`).
- Toute nouvelle surface doit réutiliser les jetons CSS existants (pas de
  valeurs magiques) et rester lisible dans les 15 thèmes.
- Les correctifs d'accessibilité/i18n d'`origin/main` (`uiLocale`, `aria-label`,
  `downloads.file`, `suggest.empty`) sont conservés dans le chrome.
